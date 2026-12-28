// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::state::{BLOCKS, NONE};
use super::support::Line;
use crate::error::Error;
use crate::lex::keyword::Keyword;
use crate::lex::kind::Kind;
use crate::parse::parser::Parser;
use cap_common::system::system::System;

impl Parser {
    pub(crate) fn cpp_condition_declaration(
        &mut self,
        system: &mut System,
        kind: u8,
    ) -> Result<bool, Error> {
        let start = self.cpp_record(system)?;
        let mut depth = 0u32;
        let mut has_semi = false;
        let mut has_eq = false;
        let mut has_brace = false;
        let mut after_brace = false;
        let mut expr_after_brace = false;
        let mut tok_idx = 0usize;
        let mut starts_decl = self.starts_declaration()
            || self.cpp_type_word()
            || (self.is_name() && self.cpp.class_template(self.text()) != NONE);
        while self.t.kind != Kind::End {
            if depth == 0 && self.is(b")") {
                break;
            }
            if depth == 0 && self.is(b";") {
                has_semi = true;
                break;
            }
            if depth == 0 && self.is(b"=") {
                has_eq = true;
            }
            if depth == 0 && self.is(b"{") && tok_idx >= 2 {
                has_brace = true;
            }
            if depth == 0 && after_brace {
                expr_after_brace = true;
            }
            if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                depth += 1;
            } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                depth = depth.saturating_sub(1);
                if depth == 0 && self.is(b"}") {
                    after_brace = true;
                }
            }
            tok_idx += 1;
            self.advance(system)?;
        }
        if expr_after_brace {
            has_brace = false;
        }
        let range = self.cpp_range(start);
        self.cpp_replay(system, range.start, range.end, NONE)?;
        if !starts_decl && self.cpp_qualified_type_ahead(system)? {
            starts_decl = true;
        }
        if has_semi && kind != 2 {
            self.scope.enter(&self.t)?;
            self.cpp_enter()?;
            self.write(system, b"(begin ")?;
            if self.starts_declaration()
                || self.cpp_type_word()
                || (self.is_name() && self.cpp.class_template(self.text()) != NONE)
                || self.cpp_qualified_type_ahead(system)?
            {
                self.declaration(system)?;
            } else {
                self.expression_statement(system)?;
            }
            self.write(system, b" ")?;
            if !self.cpp_condition_declaration(system, kind)? {
                self.write(system, if kind == 1 { b"(switch " } else { b"(if " })?;
                self.full_expression(system)?;
                self.expect(system, b")")?;
                self.write(system, b" ")?;
                self.statement(system)?;
                if kind == 0 && self.is_keyword(Keyword::Else) {
                    self.advance(system)?;
                    self.write(system, b" ")?;
                    self.statement(system)?;
                }
                self.write(system, b")")?;
            }
            self.cpp_leave(system)?;
            self.scope.leave(system)?;
            self.write(system, b")")?;
            return Ok(true);
        }
        if !starts_decl || (!has_eq && !has_brace) {
            return Ok(false);
        }
        self.scope.enter(&self.t)?;
        self.cpp_enter()?;
        if kind == 2 {
            self.write(system, b"(while 1 (begin ")?;
        } else {
            self.write(system, b"(begin ")?;
        }
        let mut s = crate::parse::declarations::Specifiers::new(self.mark());
        self.declaration_specifiers(system, &mut s)?;
        let c = self.mark();
        self.out.duplicate(system, s.type_start, s.end)?;
        let n = self.mark() - c;
        let mut name = crate::parse::declarations::Name::new();
        self.declarator(system, c, n, &mut name)?;
        let type_end = self.mark();
        if !name.given {
            self.cpp_leave(system)?;
            self.scope.leave(system)?;
            return Err(self.expected(b"a variable name in condition"));
        }
        self.cpp_declared(system, &name, c, type_end, &s)?;
        self.declare(system, name.spelling(), name.index, false)?;
        let mut ty = Line::new();
        self.cpp_copy(system, c, type_end, &mut ty)?;
        self.out.truncate(s.start);
        self.write(system, b"(local ")?;
        self.write(system, name.spelling())?;
        self.write(system, b" ")?;
        self.write(system, ty.get())?;
        if self.is(b"=") {
            self.advance(system)?;
            self.write(system, b" ")?;
            let init_start = self.mark();
            self.cpp_full_open()?;
            self.initializer(system)?;
            self.cpp_initialized(system, &name, init_start, true)?;
            self.write(system, b") ")?;
        } else {
            self.write(system, b")")?;
            self.cpp_constructed(system, &name)?;
            self.write(system, b" ")?;
        }
        self.expect(system, b")")?;
        let cond_cls = if self.cpp.variable_count > 0 {
            let v = self.cpp.variables[self.cpp.variable_count - 1];
            if v.class != NONE
                && (v.reach == super::state::Reach::Value
                    || v.reach == super::state::Reach::Reference)
            {
                v.class
            } else {
                NONE
            }
        } else {
            NONE
        };
        if kind == 2 {
            self.write(system, b"(if ")?;
            let cs = self.mark();
            self.write(system, name.spelling())?;
            let ce = self.mark();
            if cond_cls != NONE {
                let _ = self.cpp_implicit_conversion(system, cond_cls, cs, ce)?;
            }
            self.write(system, b" ")?;
            self.statement(system)?;
            self.write(system, b" (break))))")?;
        } else {
            self.write(system, if kind == 1 { b"(switch " } else { b"(if " })?;
            let cs = self.mark();
            self.write(system, name.spelling())?;
            let ce = self.mark();
            if cond_cls != NONE {
                let _ = self.cpp_implicit_conversion(system, cond_cls, cs, ce)?;
            }
            self.write(system, b" ")?;
            self.statement(system)?;
            if kind == 0 && self.is_keyword(Keyword::Else) {
                self.advance(system)?;
                self.write(system, b" ")?;
                self.statement(system)?;
            }
            self.write(system, b"))")?;
        }
        self.cpp_leave(system)?;
        self.scope.leave(system)?;
        Ok(true)
    }

    pub(crate) fn cpp_enter(&mut self) -> Result<(), Error> {
        if self.cpp.block_count == BLOCKS {
            return Err(Error::at(b"R010", &self.t, &[b"blocks nested too deeply"]));
        }
        self.cpp.blocks[self.cpp.block_count] = self.scope.depth;
        self.cpp.block_count += 1;
        Ok(())
    }

    pub(crate) fn cpp_leave(&mut self, system: &mut System) -> Result<(), Error> {
        let _ = system;
        let depth = self.scope.depth;
        let floor = self.cpp.variable_floor;
        let mut write = floor;
        let mut read = floor;
        while read < self.cpp.variable_count {
            let var = self.cpp.variables[read];
            if var.depth < depth {
                self.cpp.variables[write] = var;
                write += 1;
            }
            read += 1;
        }
        self.cpp.variable_count = write;
        if self.cpp.block_count > 0 {
            self.cpp.block_count -= 1;
        }
        self.cpp.evaluation.leave(depth);
        if depth > 0 {
            self.cpp.drop_usings(depth - 1);
            self.cpp.drop_typedefs(depth - 1);
        }
        Ok(())
    }

    pub(crate) fn cpp_block_item(&mut self, system: &mut System) -> Result<bool, Error> {
        self.cpp.evaluation.specifier = 0;
        if self.cpp_is(b"try") {
            self.cpp_try_statement(system)?;
            return Ok(true);
        }
        if self.cpp_is(b"co_return") {
            self.cpp_co_return_statement(system)?;
            return Ok(true);
        }
        if self.cpp_is(b"using") {
            self.using_declaration(system)?;
            return Ok(true);
        }
        if self.cpp_is(b"static_assert") {
            self.static_assertion(system, false)?;
            return Ok(true);
        }
        if self.constexpr_specifier(system)? {
            while self.constexpr_specifier(system)? {}
            self.declaration(system)?;
            return Ok(true);
        }
        if self.is_keyword(Keyword::If) {
            let start = self.cpp_record(system)?;
            self.advance(system)?;
            let mut neg = false;
            if self.is(b"!") {
                neg = true;
                self.advance(system)?;
            }
            let is_ce = self.cpp_is(b"consteval");
            let r = self.cpp_range(start);
            self.cpp_replay(system, r.start, r.end, NONE)?;
            if is_ce {
                self.advance(system)?;
                if neg {
                    self.advance(system)?;
                }
                self.advance(system)?;
                let t0 = self.mark();
                self.compound_statement(system)?;
                let mut then_branch = Line::new();
                self.cpp_copy(system, t0, self.mark(), &mut then_branch)?;
                self.out.truncate(t0);
                let mut else_branch = Line::new();
                if self.is_keyword(Keyword::Else) {
                    self.advance(system)?;
                    let e0 = self.mark();
                    self.statement(system)?;
                    self.cpp_copy(system, e0, self.mark(), &mut else_branch)?;
                    self.out.truncate(e0);
                } else {
                    else_branch.put(b"(begin)");
                }
                let mut form = Line::new();
                form.put(b"(if-consteval ");
                if neg {
                    form.put(else_branch.get());
                    form.put(b" ");
                    form.put(then_branch.get());
                } else {
                    form.put(then_branch.get());
                    form.put(b" ");
                    form.put(else_branch.get());
                }
                form.put(b")");
                if form.overflow {
                    return Err(self.cpp_long());
                }
                self.cpp_write_line(system, &form)?;
                return Ok(true);
            }
        }
        if self.is_keyword(Keyword::Struct)
            || self.is_keyword(Keyword::Union)
            || self.cpp_is(b"class")
        {
            let start = self.cpp_record(system)?;
            self.advance(system)?;
            self.cpp_class_attributes(system)?;
            if self.is_name() {
                self.advance(system)?;
            }
            if self.cpp_is(b"final") {
                self.advance(system)?;
            }
            let is_def = self.is(b"{") || self.is(b":");
            let r = self.cpp_range(start);
            self.cpp_replay(system, r.start, r.end, NONE)?;
            if is_def {
                let m = self.mark();
                self.class_specifier(system)?;
                let mut head = [0u8; 7];
                let len = (self.mark() - m) as usize;
                if len >= 7 {
                    self.out.copy(system, m, &mut head)?;
                }
                if len < 7 || &head != b"(local " {
                    if self.cpp.generic || self.cpp.dependent {
                        self.out.truncate(m);
                    } else {
                        self.hoist(system, m)?;
                    }
                }
                return Ok(true);
            }
        }
        if self.cpp_member_ptr_decl(system)? {
            return Ok(true);
        }
        if self.t.kind != Kind::TypedefName {
            return Ok(false);
        }
        if self.cpp_namespace_here() == NONE {
            let start = self.cpp_record(system)?;
            self.advance(system)?;
            let mut saw_angles = false;
            if self.is(b"<") {
                saw_angles = true;
                let mut d = 0u32;
                while self.t.kind != Kind::End {
                    if self.is(b"<") {
                        d += 1;
                    } else if self.is(b">") {
                        d = d.saturating_sub(1);
                        self.advance(system)?;
                        if d == 0 {
                            break;
                        }
                        continue;
                    } else if self.is(b">>") {
                        d = d.saturating_sub(2);
                        self.advance(system)?;
                        if d == 0 {
                            break;
                        }
                        continue;
                    }
                    self.advance(system)?;
                }
            }
            let mut is_stmt = false;
            let mut saw_colons = false;
            while self.is(b":") {
                self.advance(system)?;
                if !self.is(b":") {
                    break;
                }
                self.advance(system)?;
                saw_colons = true;
                if self.cpp_is(b"template") {
                    self.advance(system)?;
                }
                if !self.is_name() {
                    break;
                }
                self.advance(system)?;
                if self.is(b"<") {
                    let mut d = 0u32;
                    while self.t.kind != Kind::End {
                        if self.is(b"<") {
                            d += 1;
                        } else if self.is(b">") {
                            d = d.saturating_sub(1);
                            self.advance(system)?;
                            if d == 0 {
                                break;
                            }
                            continue;
                        } else if self.is(b">>") {
                            d = d.saturating_sub(2);
                            self.advance(system)?;
                            if d == 0 {
                                break;
                            }
                            continue;
                        }
                        self.advance(system)?;
                    }
                }
            }
            if (saw_colons || saw_angles)
                && (self.is(b"(")
                    || self.is(b"{")
                    || self.is(b"=")
                    || self.is(b";")
                    || self.is(b"++")
                    || self.is(b"--"))
            {
                is_stmt = true;
            }
            let range = self.cpp_range(start);
            self.cpp_replay(system, range.start, range.end, NONE)?;
            if is_stmt {
                self.statement(system)?;
                return Ok(true);
            }
            return Ok(false);
        }
        let start = self.cpp_record(system)?;
        let mut ns = NONE;
        let mut ty = false;
        loop {
            if !self.is_name() {
                break;
            }
            let n = if ns == NONE {
                self.cpp_namespace_here()
            } else {
                let (w, k) = self.cpp_word();
                self.cpp.namespace_in(ns, &w[..k])
            };
            if n == NONE {
                ty = self.t.kind == Kind::TypedefName;
                if ty {
                    self.advance(system)?;
                    if self.is(b"<") {
                        let mut d = 0u32;
                        while self.t.kind != Kind::End {
                            if self.is(b"<") {
                                d += 1;
                            } else if self.is(b">") {
                                d = d.saturating_sub(1);
                                self.advance(system)?;
                                if d == 0 {
                                    break;
                                }
                                continue;
                            } else if self.is(b">>") {
                                d = d.saturating_sub(2);
                                self.advance(system)?;
                                if d == 0 {
                                    break;
                                }
                                continue;
                            }
                            self.advance(system)?;
                        }
                    }
                    let mut saw_colons = false;
                    while self.is(b":") {
                        self.advance(system)?;
                        if !self.is(b":") {
                            break;
                        }
                        self.advance(system)?;
                        saw_colons = true;
                        if self.cpp_is(b"template") {
                            self.advance(system)?;
                        }
                        if !self.is_name() {
                            break;
                        }
                        self.advance(system)?;
                        if self.is(b"<") {
                            let mut d = 0u32;
                            while self.t.kind != Kind::End {
                                if self.is(b"<") {
                                    d += 1;
                                } else if self.is(b">") {
                                    d = d.saturating_sub(1);
                                    self.advance(system)?;
                                    if d == 0 {
                                        break;
                                    }
                                    continue;
                                } else if self.is(b">>") {
                                    d = d.saturating_sub(2);
                                    self.advance(system)?;
                                    if d == 0 {
                                        break;
                                    }
                                    continue;
                                }
                                self.advance(system)?;
                            }
                        }
                    }
                    if saw_colons
                        && (self.is(b"(")
                            || self.is(b"{")
                            || self.is(b"=")
                            || self.is(b"++")
                            || self.is(b"--"))
                    {
                        ty = false;
                    }
                }
                break;
            }
            self.advance(system)?;
            if !self.is(b":") {
                break;
            }
            self.advance(system)?;
            if !self.is(b":") {
                break;
            }
            self.advance(system)?;
            ns = n;
        }
        let range = self.cpp_range(start);
        self.cpp_replay(system, range.start, range.end, NONE)?;
        if ty {
            self.declaration(system)?;
        } else {
            self.statement(system)?;
        }
        Ok(true)
    }

    fn cpp_deduced_result(&mut self, system: &mut System, value: &[u8]) -> Result<(), Error> {
        let mut ty = Line::new();
        if !self.cpp_text_type(system, value, false, &mut ty)? || ty.get() == b"__auto_type" {
            return Ok(());
        }
        let mut prev_res = Line::new();
        self.cpp_get(system, self.cpp.result, &mut prev_res)?;
        let pr = prev_res.get();
        let mut tb = ty.get();
        if pr.starts_with(b"(lease ") || pr.starts_with(b"(rref ") {
            if tb.starts_with(b"(rref ") && tb.ends_with(b")") {
                tb = &tb[6..tb.len() - 1];
            } else if tb.starts_with(b"(lease write ") && tb.ends_with(b")") {
                tb = &tb[13..tb.len() - 1];
            } else if tb.starts_with(b"(lease read ") && tb.ends_with(b")") {
                tb = &tb[12..tb.len() - 1];
            }
        }
        let auto_kw: &[u8] = b"__auto_type";
        if (pr == b"(ptr __auto_type)" && tb.starts_with(b"(ptr "))
            || (pr.starts_with(b"(lease ") && ty.get().starts_with(b"(lease "))
        {
            self.cpp.result = self.cpp_put(system, ty.get())?;
        } else if let Some(pos) = super::declarations::find(pr, auto_kw) {
            let mut new_res = Line::new();
            new_res.put(&pr[..pos]);
            new_res.put(tb);
            new_res.put(&pr[pos + auto_kw.len()..]);
            if !new_res.overflow {
                self.cpp.result = self.cpp_put(system, new_res.get())?;
            }
        } else {
            self.cpp.result = self.cpp_put(system, tb)?;
        }
        if self.cpp.instance != NONE {
            let mut ir = self.cpp.instance_at(self.cpp.instance);
            ir.result = self.cpp.result;
            self.cpp.set_instance(self.cpp.instance, &ir);
        }
        let m = self.cpp.method;
        if m == NONE {
            if self.cpp.instance == NONE && self.cpp.current_function != NONE {
                let mut fun = self.cpp.function_at(self.cpp.current_function);
                fun.result = self.cpp.result;
                self.cpp.set_function(self.cpp.current_function, &fun);
            }
            return Ok(());
        }
        let mut sig = Line::new();
        let mut mem = self.cpp.member_at(m);
        self.cpp_get(system, mem.signature, &mut sig)?;
        let auto_kw: &[u8] = b"__auto_type";
        let s = sig.get();
        let pos = match super::declarations::find(s, auto_kw) {
            Some(p) => p,
            None => return Ok(()),
        };
        let mut deduced = Line::new();
        deduced.put(&s[..pos]);
        deduced.put(tb);
        deduced.put(&s[pos + auto_kw.len()..]);
        if deduced.overflow {
            return Err(self.cpp_long());
        }
        mem.signature = self.cpp_put(system, deduced.get())?;
        self.cpp.set_member(m, &mem);
        Ok(())
    }

    pub(crate) fn cpp_jump(
        &mut self,
        system: &mut System,
        k: Keyword,
        m: u64,
    ) -> Result<(), Error> {
        match k {
            Keyword::Return => {}
            _ => return Ok(()),
        }
        let end = self.mark();
        let mut line = Line::new();
        self.cpp_copy(system, m, end, &mut line)?;
        let text = line.get();
        let head: &[u8] = b"(return ";
        if line.overflow
            || text.len() <= head.len() + 1
            || &text[..head.len()] != head
            || text[text.len() - 1] != b')'
        {
            return Ok(());
        }
        let mut result = Line::new();
        self.cpp_get(system, self.cpp.result, &mut result)?;
        let r = result.get();
        let name = &text[head.len()..text.len() - 1];
        if r == b"__auto_type" || super::declarations::find(r, b"__auto_type").is_some() {
            self.cpp_deduced_result(system, name)?;
            result.clear();
            self.cpp_get(system, self.cpp.result, &mut result)?;
        }
        let r = result.get();
        if r.starts_with(b"(lease ") || r.starts_with(b"(rref ") {
            if r.starts_with(b"(rref ")
                && (name.starts_with(b"(cast (rref ")
                    || name.starts_with(b"(borrow ")
                    || name.starts_with(b"(borrow-mut "))
            {
                return Ok(());
            }
            let read = r.starts_with(b"(lease read ");
            let value_end = end - 1;
            self.out.insert(system, value_end, b")")?;
            self.out.insert(
                system,
                m + head.len() as u64,
                if read { b"(borrow " } else { b"(borrow-mut " },
            )?;
            return Ok(());
        }
        let val_start = m + head.len() as u64;
        let val_end = end - 1;
        let o = self.cpp.operand;
        let ret_class = self.cpp.class(r);
        if o.at == val_start
            && o.end == val_end
            && o.class != NONE
            && (o.reach == super::state::Reach::Value || o.reach == super::state::Reach::Reference)
        {
            if r.starts_with(b"(ptr ") || r.starts_with(b"(attributes ") {
                self.cpp_full_open()?;
                let fc = self.cpp.full_count - 1;
                self.cpp.fulls[fc].at = m;
                let converted =
                    self.cpp_implicit_pointer_conversion(system, o.class, val_start, val_end)?;
                self.cpp_full_close(system, false)?;
                if converted {
                    return Ok(());
                }
            } else if ret_class != NONE
                && o.class != ret_class
                && self.base_steps(o.class, ret_class) == 0
            {
                self.cpp_full_open()?;
                let fc = self.cpp.full_count - 1;
                self.cpp.fulls[fc].at = m;
                let converted =
                    self.cpp_implicit_convert_to(system, o.class, ret_class, val_start, val_end)?;
                self.cpp_full_close(system, false)?;
                if converted {
                    return Ok(());
                }
            } else if ret_class == NONE && r != b"void" && !r.is_empty() && r != b"__auto_type" {
                self.cpp_full_open()?;
                let fc = self.cpp.full_count - 1;
                self.cpp.fulls[fc].at = m;
                let converted =
                    self.cpp_implicit_conversion(system, o.class, val_start, val_end)?;
                self.cpp_full_close(system, false)?;
                if converted {
                    return Ok(());
                }
            }
        }
        if ret_class != NONE
            && !(o.at == val_start
                && o.end == val_end
                && (o.reach == super::state::Reach::Value
                    || o.reach == super::state::Reach::Reference)
                && (o.class == ret_class || self.base_steps(o.class, ret_class) > 0))
        {
            self.out.truncate(val_end);
            self.cpp_full_open()?;
            let fc = self.cpp.full_count - 1;
            self.cpp.fulls[fc].at = m;
            let converted = self.cpp_implicit_construct(system, ret_class, val_start)?;
            self.write(system, b")")?;
            self.cpp_full_close(system, false)?;
            if converted {
                return Ok(());
            }
        }
        let mut i = 0;
        while i < name.len() {
            if name[i] == b' ' || name[i] == b'(' {
                return Ok(());
            }
            i += 1;
        }
        let index = self.pp.intern(system, name)?;
        let mut v = self.cpp.variable_count;
        while v > 0 {
            v -= 1;
            let var = self.cpp.variables[v];
            if var.name == index {
                if var.destroy && var.class != NONE {
                    let mut moved = Line::new();
                    moved.put(b"(move ");
                    moved.put(name);
                    moved.put(b"))");
                    self.out.truncate(m + head.len() as u64);
                    return self.write(system, moved.get());
                }
                return Ok(());
            }
        }
        Ok(())
    }

    pub(crate) fn cpp_return_braced(&mut self, system: &mut System) -> Result<(), Error> {
        let mut result = Line::new();
        self.cpp_get(system, self.cpp.result, &mut result)?;
        let r = result.get();
        if r.is_empty() || r == b"void" || r == b"__auto_type" {
            return Err(self.expected(b"an expression"));
        }
        let mut l = super::lisp::Lisp::new();
        if let Some(root) = l.read(r) {
            let (c, reach) = self.cpp_reach(&l, root);
            if c != NONE && reach == super::state::Reach::Value {
                let class = self.cpp.class_at(c);
                if class.constructor != NONE || class.construct {
                    let expr_m = self.mark();
                    return self.cpp_temporary_object_args(system, expr_m, c);
                }
            }
        }
        self.write(system, b"(compound-literal ")?;
        self.write(system, r)?;
        self.write(system, b" ")?;
        self.compound_literal(system)?;
        self.write(system, b")")
    }
}
