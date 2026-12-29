// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::keyword::Keyword;
use crate::lex::kind::Kind;
use crate::parse::parse_ctx::ParseCtx;

use super::Parser;

impl Parser {
    pub fn asm_clobbers(&mut self, system: &mut System) -> Result<(), Error> {
        self.strings(system)?;
        while self.is(b",") {
            self.advance(system)?;
            if self.t.kind != Kind::StringLiteral {
                return Err(self.expected(b"a string literal"));
            }
            self.write(system, b" ")?;
            self.strings(system)?;
        }
        Ok(())
    }

    pub fn asm_goto_labels(&mut self, system: &mut System) -> Result<(), Error> {
        loop {
            if !self.is_name() {
                return Err(self.expected(b"a label name"));
            }
            self.write_token(system)?;
            self.advance(system)?;
            if !self.is(b",") {
                return Ok(());
            }
            self.advance(system)?;
            self.write(system, b" ")?;
        }
    }

    pub fn asm_operand(&mut self, system: &mut System) -> Result<(), Error> {
        self.write(system, b"[")?;
        if self.is(b"[") {
            self.advance(system)?;
            if !self.is_name() {
                return Err(self.expected(b"an operand name"));
            }
            self.write_token(system)?;
            self.write(system, b" ")?;
            self.advance(system)?;
            self.expect(system, b"]")?;
        }
        if self.t.kind != Kind::StringLiteral {
            return Err(self.expected(b"a constraint string"));
        }
        self.strings(system)?;
        self.expect(system, b"(")?;
        self.write(system, b" ")?;
        self.expression(system)?;
        self.expect(system, b")")?;
        self.write(system, b"]")
    }

    pub fn asm_operands(&mut self, system: &mut System) -> Result<(), Error> {
        self.asm_operand(system)?;
        while self.is(b",") {
            self.advance(system)?;
            self.write(system, b" ")?;
            self.asm_operand(system)?;
        }
        Ok(())
    }

    pub fn asm_qualifier(&mut self, system: &mut System) -> Result<(), Error> {
        let entry: &[u8] = match self.t.keyword {
            Keyword::Volatile => b", :volatile true",
            Keyword::Inline => b", :inline true",
            _ => b", :goto true",
        };
        self.write(system, entry)?;
        self.advance(system)
    }

    pub fn asm_statement(&mut self, system: &mut System) -> Result<(), Error> {
        self.advance(system)?;
        self.write(system, b"(asm ")?;
        let q0 = self.mark();
        while self.is_keyword(Keyword::Volatile)
            || self.is_keyword(Keyword::Inline)
            || self.is_keyword(Keyword::Goto)
        {
            self.asm_qualifier(system)?;
        }
        let q1 = self.mark();
        if q1 > q0 {
            self.map(system, q0, q1)?;
            self.write(system, b" ")?;
        }
        self.expect(system, b"(")?;
        if self.t.kind != Kind::StringLiteral {
            return Err(self.expected(b"a string literal"));
        }
        self.strings(system)?;
        let mut section = 0;
        while self.is(b":") && section < 4 {
            self.advance(system)?;
            self.write(system, b" [")?;
            if section < 2 {
                if self.is(b"[") || self.t.kind == Kind::StringLiteral {
                    self.asm_operands(system)?;
                }
            } else if section == 2 {
                if self.t.kind == Kind::StringLiteral {
                    self.asm_clobbers(system)?;
                }
            } else if self.is_name() {
                self.asm_goto_labels(system)?;
            }
            self.write(system, b"]")?;
            section += 1;
        }
        self.expect(system, b")")?;
        self.write(system, b")")?;
        self.expect(system, b";")
    }

    pub fn block_item(&mut self, system: &mut System) -> Result<(), Error> {
        if self.is_keyword(Keyword::Extension) {
            self.advance(system)?;
            return self.block_item(system);
        }
        if self.is_keyword(Keyword::Label) {
            self.advance(system)?;
            self.write(system, b"(local-label")?;
            loop {
                if !self.is_name() {
                    return Err(self.expected(b"a label name"));
                }
                self.write(system, b" ")?;
                self.write_token(system)?;
                self.advance(system)?;
                if !self.is(b",") {
                    break;
                }
                self.advance(system)?;
            }
            self.write(system, b")")?;
            return self.expect(system, b";");
        }
        if self.dialect.cpp && self.cpp_block_item(system)? {
            return Ok(());
        }
        if self.starts_declaration() {
            return self.declaration(system);
        }
        self.statement(system)
    }

    pub fn compound_statement(&mut self, system: &mut System) -> Result<(), Error> {
        self.compound_statement_in(system, self.ctx)
    }

    pub fn expression_statement(&mut self, system: &mut System) -> Result<(), Error> {
        if self.is(b";") {
            self.write(system, b"(begin)")?;
            return self.advance(system);
        }
        let m = self.mark();
        let identifier = if self.t.kind == Kind::Identifier {
            self.t.length as u64
        } else {
            0
        };
        self.full_expression(system)?;
        if self.is(b":") && identifier > 0 && self.mark() - m == identifier {
            self.advance(system)?;
            self.wrap(system, m, b"(label ")?;
            self.write(system, b" ")?;
            self.statement(system)?;
            return self.write(system, b")");
        }
        self.expect(system, b";")
    }

    pub fn iteration_statement(&mut self, system: &mut System) -> Result<(), Error> {
        if self.is_keyword(Keyword::While) {
            self.advance(system)?;
            self.expect(system, b"(")?;
            if self.dialect.cpp && self.cpp_condition_declaration(system, 2)? {
                return Ok(());
            }
            self.write(system, b"(while ")?;
            let cond_start = self.mark();
            self.full_expression(system)?;
            if self.dialect.cpp {
                let cond_end = self.mark();
                let co = self.cpp.operand;
                if co.at == cond_start
                    && co.end == cond_end
                    && co.class != crate::cpp::state::NONE
                    && (co.reach == crate::cpp::state::Reach::Value
                        || co.reach == crate::cpp::state::Reach::Reference)
                {
                    let _ = self.cpp_implicit_conversion(system, co.class, cond_start, cond_end)?;
                }
            }
            self.expect(system, b")")?;
            self.write(system, b" ")?;
            self.statement(system)?;
            return self.write(system, b")");
        }
        if self.is_keyword(Keyword::Do) {
            self.advance(system)?;
            self.write(system, b"(do-while ")?;
            self.statement(system)?;
            self.expect_keyword(system, Keyword::While, b"`while`")?;
            self.expect(system, b"(")?;
            self.write(system, b" ")?;
            let cond_start = self.mark();
            self.full_expression(system)?;
            if self.dialect.cpp {
                let cond_end = self.mark();
                let co = self.cpp.operand;
                if co.at == cond_start
                    && co.end == cond_end
                    && co.class != crate::cpp::state::NONE
                    && (co.reach == crate::cpp::state::Reach::Value
                        || co.reach == crate::cpp::state::Reach::Reference)
                {
                    let _ = self.cpp_implicit_conversion(system, co.class, cond_start, cond_end)?;
                }
            }
            self.expect(system, b")")?;
            self.write(system, b")")?;
            return self.expect(system, b";");
        }
        self.advance(system)?;
        self.expect(system, b"(")?;
        if self.dialect.cpp && self.cpp_range_for(system)? {
            return Ok(());
        }
        self.scope.enter(&self.t)?;
        self.write(system, b"(for ")?;
        if self.starts_declaration() {
            self.write(system, b"(begin ")?;
            self.declaration(system)?;
            self.write(system, b")")?;
        } else {
            if self.is(b";") {
                self.write(system, b"(begin)")?;
            } else {
                self.full_expression(system)?;
            }
            self.expect(system, b";")?;
        }
        self.write(system, b" ")?;
        if self.is(b";") {
            self.write(system, b"(begin)")?;
        } else {
            self.full_expression(system)?;
        }
        self.expect(system, b";")?;
        self.write(system, b" ")?;
        if self.is(b")") {
            self.write(system, b"(begin)")?;
        } else {
            self.full_expression(system)?;
        }
        self.expect(system, b")")?;
        self.write(system, b" ")?;
        self.statement(system)?;
        self.scope.leave(system)?;
        self.write(system, b")")
    }

    pub fn jump_statement(&mut self, system: &mut System) -> Result<(), Error> {
        let k = self.t.keyword;
        let m = self.mark();
        self.advance(system)?;
        match k {
            Keyword::Goto => {
                if self.is(b"*") {
                    self.advance(system)?;
                    self.write(system, b"(goto-indirect ")?;
                    self.expression(system)?;
                } else {
                    if !self.is_name() {
                        return Err(self.expected(b"a label name"));
                    }
                    self.write(system, b"(goto ")?;
                    self.write_token(system)?;
                    self.advance(system)?;
                }
                self.write(system, b")")?;
            }
            Keyword::Continue => self.write(system, b"(continue)")?,
            Keyword::Break => self.write(system, b"(break)")?,
            _ => {
                self.write(system, b"(return")?;
                if !self.is(b";") {
                    self.write(system, b" ")?;
                    if self.dialect.cpp {
                        self.cpp_full_open()?;
                        if self.is(b"{") {
                            self.cpp_return_braced(system)?;
                        } else {
                            self.expression(system)?;
                        }
                        self.cpp_full_close(system, true)?;
                    } else {
                        self.expression(system)?;
                    }
                }
                self.write(system, b")")?;
            }
        }
        if self.dialect.cpp {
            self.cpp_jump(system, k, m)?;
        }
        self.expect(system, b";")
    }

    pub fn labeled_statement(&mut self, system: &mut System) -> Result<(), Error> {
        if self.is_keyword(Keyword::Default) {
            self.advance(system)?;
            self.write(system, b"(default ")?;
        } else {
            self.advance(system)?;
            let m = self.mark();
            self.write(system, b"(case ")?;
            self.constant_expression(system)?;
            if self.is(b"...") {
                self.advance(system)?;
                self.out.remove(system, m, m + 6)?;
                self.wrap(system, m, b"(case-range ")?;
                self.write(system, b" ")?;
                self.constant_expression(system)?;
            }
            self.write(system, b" ")?;
        }
        self.expect(system, b":")?;
        self.statement(system)?;
        self.write(system, b")")
    }

    pub fn selection_statement(&mut self, system: &mut System) -> Result<(), Error> {
        let switch = self.is_keyword(Keyword::Switch);
        self.advance(system)?;
        if !switch && self.dialect.cpp && self.cpp_is(b"constexpr") {
            return self.if_constexpr(system);
        }
        self.expect(system, b"(")?;
        if self.dialect.cpp && self.cpp_condition_declaration(system, if switch { 1 } else { 0 })? {
            return Ok(());
        }
        self.write(system, if switch { b"(switch " } else { b"(if " })?;
        let cond_start = self.mark();
        self.full_expression(system)?;
        if self.dialect.cpp {
            let cond_end = self.mark();
            let co = self.cpp.operand;
            if co.at == cond_start
                && co.end == cond_end
                && co.class != crate::cpp::state::NONE
                && (co.reach == crate::cpp::state::Reach::Value
                    || co.reach == crate::cpp::state::Reach::Reference)
            {
                let _ = self.cpp_implicit_conversion(system, co.class, cond_start, cond_end)?;
            }
        }
        self.expect(system, b")")?;
        self.write(system, b" ")?;
        self.statement(system)?;
        if !switch && self.is_keyword(Keyword::Else) {
            self.advance(system)?;
            self.write(system, b" ")?;
            self.statement(system)?;
        }
        self.write(system, b")")
    }

    pub fn statement(&mut self, system: &mut System) -> Result<(), Error> {
        self.nest()?;
        while self.is_keyword(Keyword::Attribute) || self.is(b"[[") {
            let m = self.mark();
            self.attribute_specifier(system)?;
            let end = self.mark();
            if end > m {
                self.out.remove(system, m, end)?;
            }
        }
        let result = if self.is(b"{") {
            self.compound_statement(system)
        } else if self.t.kind == Kind::Keyword {
            match self.t.keyword {
                Keyword::Case | Keyword::Default => self.labeled_statement(system),
                Keyword::If | Keyword::Switch => self.selection_statement(system),
                Keyword::While | Keyword::Do | Keyword::For => self.iteration_statement(system),
                Keyword::Goto | Keyword::Continue | Keyword::Break | Keyword::Return => {
                    self.jump_statement(system)
                }
                Keyword::Asm => self.asm_statement(system),
                _ => self.expression_statement(system),
            }
        } else {
            self.expression_statement(system)
        };
        self.depth -= 1;
        result
    }

    pub(super) fn compound_statement_in(
        &mut self,
        system: &mut System,
        ctx: ParseCtx,
    ) -> Result<(), Error> {
        if !self.is(b"{") {
            return Err(self.expected(b"`{`"));
        }
        self.scope.enter(&self.t)?;
        if ctx.entering_fn_body {
            let mut p = 0;
            while p < self.fn_param_count {
                let name = self.fn_params[p];
                if name != crate::lex::token::NO_NAME {
                    self.scope.bind(system, name, false)?;
                }
                p += 1;
            }
            self.fn_param_count = 0;
        }
        let body_ctx = ctx.with_entering_fn_body(false);
        let prev_ctx = self.ctx;
        self.ctx = body_ctx;
        let advance_res = self.advance(system);
        if let Err(e) = advance_res {
            self.ctx = prev_ctx;
            let _ = self.scope.leave(system);
            return Err(e);
        }
        if self.dialect.cpp
            && let Err(e) = self.cpp_enter()
        {
            self.ctx = prev_ctx;
            let _ = self.scope.leave(system);
            return Err(e);
        }
        if let Err(e) = self.write(system, b"(begin") {
            self.ctx = prev_ctx;
            if self.dialect.cpp {
                let _ = self.cpp_leave(system);
            }
            let _ = self.scope.leave(system);
            return Err(e);
        }
        if let Err(e) = self.flush(system) {
            self.ctx = prev_ctx;
            if self.dialect.cpp {
                let _ = self.cpp_leave(system);
            }
            let _ = self.scope.leave(system);
            return Err(e);
        }
        let mut body_err = Ok(());
        while !self.is(b"}") && self.t.kind != Kind::End {
            if let Err(e) = self.write(system, b"\n") {
                body_err = Err(e);
                break;
            }
            if let Err(e) = self.loc(system) {
                body_err = Err(e);
                break;
            }
            let item_mark = self.mark();
            let h_mark = self.hoisted.length();
            if self.dialect.cpp {
                self.cpp.item = item_mark;
            }
            if let Err(e) = self.block_item(system) {
                body_err = Err(e);
                break;
            }
            if body_ctx.in_stmt_expr > 0
                && !self.dialect.cpp
                && self.hoisted.length() > h_mark
                && let Err(e) = self.splice_hoisted(system, item_mark, h_mark)
            {
                body_err = Err(e);
                break;
            }
            if let Err(e) = self.flush(system) {
                body_err = Err(e);
                break;
            }
        }
        self.ctx = prev_ctx;
        if self.dialect.cpp {
            let _ = self.cpp_leave(system);
        }
        if body_err.is_err() {
            let _ = self.scope.leave(system);
            return body_err;
        }
        self.write(system, b")")?;
        if !self.is(b"}") {
            let _ = self.scope.leave(system);
            return Err(self.expected(b"`}`"));
        }
        self.scope.leave(system)?;
        self.advance(system)
    }

    pub(crate) fn full_expression(&mut self, system: &mut System) -> Result<(), Error> {
        if !self.dialect.cpp {
            return self.expression(system);
        }
        self.cpp_full_open()?;
        self.expression(system)?;
        self.cpp_full_close(system, false)
    }
}
