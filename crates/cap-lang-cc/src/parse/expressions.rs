// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::parser::Parser;
use crate::error::Error;
use crate::lex::keyword::Keyword;
use crate::lex::kind::Kind;
use crate::lex::literal::Literal;
use crate::lex::token::WORD;
use cap_common::system::system::System;

pub const NESTING: u32 = 1024;

type Operators = [(&'static [u8], &'static [u8])];

const MULTIPLICATIVE: [(&[u8], &[u8]); 3] = [(b"*", b"(mul "), (b"/", b"(div "), (b"%", b"(rem ")];
const ADDITIVE: [(&[u8], &[u8]); 2] = [(b"+", b"(add "), (b"-", b"(sub ")];
const SHIFT: [(&[u8], &[u8]); 2] = [(b"<<", b"(shl "), (b">>", b"(shr ")];
const RELATIONAL: [(&[u8], &[u8]); 4] = [
    (b"<", b"(lt "),
    (b">", b"(gt "),
    (b"<=", b"(le "),
    (b">=", b"(ge "),
];
const EQUALITY: [(&[u8], &[u8]); 2] = [(b"==", b"(eq "), (b"!=", b"(ne ")];
const AND: [(&[u8], &[u8]); 1] = [(b"&", b"(and ")];
const EXCLUSIVE_OR: [(&[u8], &[u8]); 1] = [(b"^", b"(xor ")];
const INCLUSIVE_OR: [(&[u8], &[u8]); 1] = [(b"|", b"(or ")];
const LOGICAL_AND: [(&[u8], &[u8]); 1] = [(b"&&", b"(and-then ")];
const LOGICAL_OR: [(&[u8], &[u8]); 1] = [(b"||", b"(or-else ")];

const ASSIGNMENT: [(&[u8], &[u8]); 11] = [
    (b"=", b"(set! "),
    (b"*=", b"(set-op! mul "),
    (b"/=", b"(set-op! div "),
    (b"%=", b"(set-op! rem "),
    (b"+=", b"(set-op! add "),
    (b"-=", b"(set-op! sub "),
    (b"<<=", b"(set-op! shl "),
    (b">>=", b"(set-op! shr "),
    (b"&=", b"(set-op! and "),
    (b"^=", b"(set-op! xor "),
    (b"|=", b"(set-op! or "),
];

pub(crate) fn spelling_of(head: &[u8]) -> Option<&'static [u8]> {
    let levels: [&Operators; 11] = [
        &MULTIPLICATIVE,
        &ADDITIVE,
        &SHIFT,
        &RELATIONAL,
        &EQUALITY,
        &AND,
        &EXCLUSIVE_OR,
        &INCLUSIVE_OR,
        &LOGICAL_AND,
        &LOGICAL_OR,
        &ASSIGNMENT,
    ];
    let mut l = 0;
    while l < levels.len() {
        let operators = levels[l];
        let mut i = 0;
        while i < operators.len() {
            let h = operators[i].1;
            if h.len() == head.len() + 2 && &h[1..h.len() - 1] == head {
                return Some(operators[i].0);
            }
            i += 1;
        }
        l += 1;
    }
    None
}

impl Parser {
    fn operator(&self, operators: &Operators) -> Option<&'static [u8]> {
        if self.t.kind != Kind::Punctuator {
            return None;
        }
        let mut i = 0;
        while i < operators.len() {
            if self.text() == operators[i].0 {
                return Some(operators[i].1);
            }
            i += 1;
        }
        None
    }

    pub(crate) fn starts_type_ahead(&mut self, system: &mut System) -> Result<bool, Error> {
        self.starts_type_ahead_for(system, true)
    }

    pub(crate) fn starts_type_ahead_for(
        &mut self,
        system: &mut System,
        in_cast: bool,
    ) -> Result<bool, Error> {
        if !self.starts_type() {
            return Ok(false);
        }
        if self.dialect.cpp
            && self.t.kind == Kind::TypedefName
            && self.cpp_functional_cast_ahead(system)?
        {
            return Ok(false);
        }
        if !self.dialect.cpp
            || self.t.kind != Kind::TypedefName
            || self.cpp_namespace_here() == crate::cpp::state::NONE
        {
            return Ok(true);
        }
        self.cpp_qualified_type_ahead_for(system, in_cast)
    }

    pub(crate) fn starts_type(&self) -> bool {
        if self.t.kind == Kind::TypedefName
            || self.is(b"[[")
            || self.is_imaginary()
            || (self.dialect.cpp
                && self.cpp.class != crate::cpp::state::NONE
                && self.t.kind == Kind::Identifier
                && (self.cpp.member_typedef_visible(self.cpp.class, self.text())
                    != crate::cpp::state::NONE
                    || self.cpp.nested_class_visible(self.cpp.class, self.text())
                        != crate::cpp::state::NONE
                    || self.cpp.member_class_template(self.cpp.class, self.text())
                        != crate::cpp::state::NONE
                    || self.cpp.member_alias_template(self.cpp.class, self.text())
                        != crate::cpp::state::NONE))
        {
            return true;
        }
        if self.t.kind != Kind::Keyword {
            return false;
        }
        match self.t.keyword {
            Keyword::Void
            | Keyword::Char
            | Keyword::Short
            | Keyword::Int
            | Keyword::Long
            | Keyword::Float
            | Keyword::Double
            | Keyword::Signed
            | Keyword::Unsigned
            | Keyword::Bool
            | Keyword::Complex
            | Keyword::Int128
            | Keyword::Intcap
            | Keyword::IntcapT
            | Keyword::UintcapT
            | Keyword::AutoType
            | Keyword::Struct
            | Keyword::Union
            | Keyword::Enum
            | Keyword::Typeof
            | Keyword::Const
            | Keyword::Restrict
            | Keyword::CheriCast
            | Keyword::Volatile
            | Keyword::Atomic
            | Keyword::Alignas
            | Keyword::Attribute => true,
            _ => false,
        }
    }

    pub(crate) fn nest(&mut self) -> Result<(), Error> {
        self.depth += 1;
        if self.depth > NESTING {
            return Err(Error::at(b"R010", &self.t, &[b"nested too deeply"]));
        }
        Ok(())
    }

    pub fn primary_expression(&mut self, system: &mut System) -> Result<(), Error> {
        if self.dialect.cpp && self.cpp_primary(system)? {
            return Ok(());
        }
        match self.t.kind {
            Kind::Identifier => {
                let (w, n) = self.pp.word(&self.t);
                let is_func = match &w[..n] {
                    b"__func__" | b"__FUNCTION__" | b"__PRETTY_FUNCTION__" => true,
                    _ => false,
                };
                if self.function_name_length > 0 && is_func {
                    let mut name = [0u8; 128];
                    let l = self.function_name_length;
                    name[..l].copy_from_slice(&self.function_name[..l]);
                    self.write(system, b"\"")?;
                    self.write(system, &name[..l])?;
                    self.write(system, b"\"")?;
                    return self.advance(system);
                }
                self.write_token(system)?;
                self.advance(system)
            }
            Kind::Number | Kind::Character => self.constant(system),
            Kind::StringLiteral => self.strings(system),
            Kind::Keyword => match self.t.keyword {
                Keyword::Generic => self.generic_selection(system),
                Keyword::BuiltinVaArg
                | Keyword::BuiltinOffsetof
                | Keyword::BuiltinTypesCompatible => self.builtin_expression(system),
                _ => Err(self.expected(b"an expression")),
            },
            _ => {
                if self.is(b"(") {
                    self.nest()?;
                    self.advance(system)?;
                    if self.is(b"{") {
                        let m = self.mark();
                        let saved_init = self.cpp.initialized;
                        let saved_direct = self.cpp.direct;
                        let saved_copying = self.cpp.copying;
                        self.hold += 1;
                        self.in_stmt_expr += 1;
                        self.compound_statement(system)?;
                        self.in_stmt_expr -= 1;
                        self.hold -= 1;
                        self.cpp.initialized = saved_init;
                        self.cpp.direct = saved_direct;
                        self.cpp.copying = saved_copying;
                        if self.dialect.cpp {
                            self.cpp_reanchor_operand(m);
                        }
                    } else {
                        self.expression(system)?;
                    }
                    self.depth -= 1;
                    return self.expect(system, b")");
                }
                Err(self.expected(b"an expression"))
            }
        }
    }

    pub fn generic_selection(&mut self, system: &mut System) -> Result<(), Error> {
        self.advance(system)?;
        self.expect(system, b"(")?;
        self.write(system, b"(generic ")?;
        self.assignment_expression(system)?;
        self.expect(system, b",")?;
        self.generic_assoc_list(system)?;
        self.expect(system, b")")?;
        self.write(system, b")")
    }

    pub fn generic_assoc_list(&mut self, system: &mut System) -> Result<(), Error> {
        self.generic_association(system)?;
        while self.is(b",") {
            self.advance(system)?;
            self.generic_association(system)?;
        }
        Ok(())
    }

    pub fn generic_association(&mut self, system: &mut System) -> Result<(), Error> {
        self.write(system, b" [")?;
        if self.is_keyword(Keyword::Default) {
            self.write(system, b":default")?;
            self.advance(system)?;
        } else {
            self.type_name(system)?;
        }
        self.expect(system, b":")?;
        self.write(system, b" ")?;
        self.assignment_expression(system)?;
        self.write(system, b"]")
    }

    pub fn builtin_expression(&mut self, system: &mut System) -> Result<(), Error> {
        let k = self.t.keyword;
        self.advance(system)?;
        self.expect(system, b"(")?;
        match k {
            Keyword::BuiltinVaArg => {
                self.write(system, b"(va-arg ")?;
                self.assignment_expression(system)?;
                self.expect(system, b",")?;
                self.write(system, b" ")?;
                self.type_name(system)?;
            }
            Keyword::BuiltinOffsetof => {
                self.write(system, b"(offsetof ")?;
                self.type_name(system)?;
                self.expect(system, b",")?;
                self.member_designator(system)?;
            }
            _ => {
                self.write(system, b"(types-compatible? ")?;
                self.type_name(system)?;
                self.expect(system, b",")?;
                self.write(system, b" ")?;
                self.type_name(system)?;
            }
        }
        self.expect(system, b")")?;
        self.write(system, b")")
    }

    pub fn member_designator(&mut self, system: &mut System) -> Result<(), Error> {
        if !self.is_name() {
            return Err(self.expected(b"a member name"));
        }
        self.write(system, b" ")?;
        self.write_token(system)?;
        self.advance(system)?;
        loop {
            if self.is(b".") {
                self.advance(system)?;
                if !self.is_name() {
                    return Err(self.expected(b"a member name"));
                }
                self.write(system, b" ")?;
                self.write_token(system)?;
                self.advance(system)?;
            } else if self.is(b"[") {
                self.advance(system)?;
                self.write(system, b" (at ")?;
                self.expression(system)?;
                self.expect(system, b"]")?;
                self.write(system, b")")?;
            } else {
                return Ok(());
            }
        }
    }

    pub fn postfix_expression(&mut self, system: &mut System) -> Result<(), Error> {
        let m = self.mark();
        self.primary_expression(system)?;
        while self.starts_postfix() {
            self.postfix_suffix(system, m)?;
        }
        Ok(())
    }

    fn starts_postfix(&self) -> bool {
        self.is(b"[")
            || self.is(b"(")
            || self.is(b".")
            || self.is(b"->")
            || self.is(b"++")
            || self.is(b"--")
    }

    pub fn postfix_suffix(&mut self, system: &mut System, m: u64) -> Result<(), Error> {
        if self.dialect.cpp && self.cpp_postfix(system, m)? {
            return Ok(());
        }
        if self.is(b"[") {
            self.advance(system)?;
            self.wrap(system, m, b"(index ")?;
            self.write(system, b" ")?;
            self.expression(system)?;
            self.expect(system, b"]")?;
            return self.write(system, b")");
        }
        if self.is(b"(") {
            let explicit = self.cpp.explicit_at == m;
            self.cpp.explicit_at = u64::MAX;
            let (builtin_call, is_launder) = if self.dialect.cpp {
                let mut callee = crate::cpp::support::Line::new();
                if self.cpp_copy(system, m, self.mark(), &mut callee).is_ok() {
                    let cb = callee.get();
                    (cb.starts_with(b"__builtin_"), cb == b"__builtin_launder")
                } else {
                    (false, false)
                }
            } else {
                (false, false)
            };
            let mut launder_op = (crate::cpp::state::NONE, crate::cpp::state::Reach::Value);
            self.advance(system)?;
            self.wrap(system, m, b"(call ")?;
            if !self.is(b")") {
                self.write(system, b" ")?;
                if builtin_call {
                    let mut arg_i = 0usize;
                    loop {
                        let am = self.mark();
                        self.assignment_expression(system)?;
                        let ae = self.mark();
                        let ao = self.cpp.operand;
                        if is_launder && arg_i == 0 && ao.at == am && ao.end == ae {
                            launder_op = (ao.class, ao.reach);
                        }
                        if !is_launder
                            && ao.at == am
                            && ao.end == ae
                            && ao.class != crate::cpp::state::NONE
                            && (ao.reach == crate::cpp::state::Reach::Value
                                || ao.reach == crate::cpp::state::Reach::Reference)
                            && !self.cpp_implicit_conversion(system, ao.class, am, ae)?
                        {
                            let _ =
                                self.cpp_implicit_pointer_conversion(system, ao.class, am, ae)?;
                        }
                        arg_i += 1;
                        if !self.is(b",") {
                            break;
                        }
                        self.advance(system)?;
                        self.write(system, b" ")?;
                    }
                } else {
                    self.argument_expression_list(system)?;
                }
            }
            self.expect(system, b")")?;
            self.write(system, b")")?;
            if explicit {
                self.wrap(system, m, crate::cpp::templates::EXPLICIT_ARGS)?;
            }
            if is_launder && launder_op.0 != crate::cpp::state::NONE {
                self.cpp_operand(m, launder_op.0, launder_op.1);
            }
            return Ok(());
        }
        if self.is(b".") || self.is(b"->") {
            let arrow = self.is(b"->");
            self.advance(system)?;
            if !self.is_name() {
                return Err(self.expected(b"a member name"));
            }
            if arrow {
                self.wrap(system, m, b"(field (deref ")?;
                self.write(system, b") ")?;
            } else {
                self.wrap(system, m, b"(field ")?;
                self.write(system, b" ")?;
            }
            self.write_token(system)?;
            self.advance(system)?;
            return self.write(system, b")");
        }
        let head: &[u8] = if self.is(b"++") {
            b"(post-inc "
        } else {
            b"(post-dec "
        };
        self.advance(system)?;
        self.wrap(system, m, head)?;
        self.write(system, b")")
    }

    pub fn argument_expression_list(&mut self, system: &mut System) -> Result<(), Error> {
        self.assignment_expression(system)?;
        while self.is(b",") {
            self.advance(system)?;
            self.write(system, b" ")?;
            self.assignment_expression(system)?;
        }
        Ok(())
    }

    pub fn unary_expression(&mut self, system: &mut System) -> Result<(), Error> {
        self.origin_note(system)?;
        if self.is(b"++") || self.is(b"--") {
            let head: &[u8] = if self.is(b"++") {
                b"(pre-inc "
            } else {
                b"(pre-dec "
            };
            let op: &[u8] = if self.is(b"++") { b"++" } else { b"--" };
            let m = self.mark();
            self.advance(system)?;
            self.write(system, head)?;
            let inner = self.mark();
            self.nest()?;
            self.unary_expression(system)?;
            self.depth -= 1;
            if self.dialect.cpp && self.cpp_prefix(system, m, inner, op)? {
                return Ok(());
            }
            return self.write(system, b")");
        }
        if self.is(b"&")
            || self.is(b"*")
            || self.is(b"+")
            || self.is(b"-")
            || self.is(b"~")
            || self.is(b"!")
        {
            let not = self.is(b"!");
            let star = self.is(b"*");
            let amp = self.is(b"&");
            let op = [self.pp.text[0]];
            let m = self.mark();
            self.unary_operator(system)?;
            let inner = self.mark();
            if star && self.is(b"]") {
                self.out.truncate(m);
                return self.write(system, b"*");
            }
            self.nest()?;
            self.cast_expression(system)?;
            self.depth -= 1;
            if self.dialect.cpp && !amp && self.cpp_prefix(system, m, inner, &op)? {
                return Ok(());
            }
            if self.dialect.cpp && (star || not) {
                let end = self.mark();
                let o = self.cpp.operand;
                if o.at == inner
                    && o.end == end
                    && o.class != crate::cpp::state::NONE
                    && (o.reach == crate::cpp::state::Reach::Value
                        || o.reach == crate::cpp::state::Reach::Reference)
                {
                    if not {
                        if !self.cpp_implicit_conversion(system, o.class, inner, end)? {
                            let _ =
                                self.cpp_implicit_pointer_conversion(system, o.class, inner, end)?;
                        }
                    } else {
                        let _ =
                            self.cpp_implicit_pointer_conversion(system, o.class, inner, end)?;
                    }
                }
            }
            if not {
                return self.write(system, b" (the int 0))");
            }
            self.write(system, b")")?;
            if self.dialect.cpp && (star || amp) {
                self.cpp_unary(m, inner, star);
            }
            return Ok(());
        }
        if self.is_keyword(Keyword::Sizeof)
            || self.is_keyword(Keyword::Alignof)
            || (self.dialect.cpp && self.cpp_is(b"alignof"))
        {
            let head: &[u8] = if self.is_keyword(Keyword::Sizeof) {
                b"(sizeof "
            } else {
                b"(alignof "
            };
            self.advance(system)?;
            self.write(system, head)?;
            if self.is(b"(") {
                self.advance(system)?;
                self.nest()?;
                self.sizeof_operand(system)?;
                self.depth -= 1;
            } else {
                self.write(system, b"(typeof ")?;
                self.nest()?;
                self.unary_expression(system)?;
                self.depth -= 1;
                self.write(system, b")")?;
            }
            return self.write(system, b")");
        }
        if self.is(b"&&") {
            self.advance(system)?;
            if !self.is_name() {
                return Err(self.expected(b"a label name"));
            }
            self.write(system, b"(label-address ")?;
            self.write_token(system)?;
            self.advance(system)?;
            return self.write(system, b")");
        }
        if self.is_keyword(Keyword::Extension) {
            self.advance(system)?;
            return self.cast_expression(system);
        }
        if self.t.kind == Kind::Identifier {
            let (w, n) = self.pp.word(&self.t);
            let is_part = match &w[..n] {
                b"__real__" | b"__real" | b"__imag__" | b"__imag" => true,
                _ => false,
            };
            if is_part {
                let head: &[u8] = if w[2] == b'r' {
                    b"(complex-real "
                } else {
                    b"(complex-imag "
                };
                self.advance(system)?;
                self.write(system, head)?;
                self.nest()?;
                self.cast_expression(system)?;
                self.depth -= 1;
                return self.write(system, b")");
            }
        }
        self.postfix_expression(system)
    }

    pub fn sizeof_operand(&mut self, system: &mut System) -> Result<(), Error> {
        let m = self.mark();
        if self.starts_type_ahead_for(system, false)? {
            self.type_name(system)?;
            self.expect(system, b")")?;
            if self.is(b"{") {
                self.wrap(system, m, b"(compound-literal ")?;
                self.write(system, b" ")?;
                self.compound_literal(system)?;
                self.write(system, b")")?;
                while self.starts_postfix() {
                    self.postfix_suffix(system, m)?;
                }
                self.wrap(system, m, b"(typeof ")?;
                self.write(system, b")")?;
            }
            return Ok(());
        }
        self.write(system, b"(typeof ")?;
        let e = self.mark();
        if self.is(b"{") {
            let saved_init = self.cpp.initialized;
            let saved_direct = self.cpp.direct;
            let saved_copying = self.cpp.copying;
            self.hold += 1;
            self.in_stmt_expr += 1;
            self.compound_statement(system)?;
            self.in_stmt_expr -= 1;
            self.hold -= 1;
            self.cpp.initialized = saved_init;
            self.cpp.direct = saved_direct;
            self.cpp.copying = saved_copying;
        } else {
            self.expression(system)?;
        }
        self.expect(system, b")")?;
        while self.starts_postfix() {
            self.postfix_suffix(system, e)?;
        }
        self.write(system, b")")
    }

    pub fn unary_operator(&mut self, system: &mut System) -> Result<(), Error> {
        let head: &[u8] = match self.text() {
            b"&" => b"(addr-of ",
            b"*" => b"(deref ",
            b"+" => b"(pos ",
            b"-" => b"(neg ",
            b"~" => b"(not ",
            _ => b"(eq ",
        };
        self.advance(system)?;
        self.write(system, head)
    }

    pub fn cast_expression(&mut self, system: &mut System) -> Result<(), Error> {
        self.origin_note(system)?;
        if self.is(b"(") {
            let m = self.mark();
            self.advance(system)?;
            self.nest()?;
            self.parenthesized_expression(system, m)?;
            self.depth -= 1;
            return Ok(());
        }
        self.unary_expression(system)
    }

    pub fn parenthesized_expression(&mut self, system: &mut System, m: u64) -> Result<(), Error> {
        if self.starts_type_ahead(system)? {
            let address = self.is_keyword(Keyword::CheriCast) && {
                let (w, n) = self.pp.word(&self.t);
                &w[..n] == b"__cheri_addr"
            };
            self.type_name(system)?;
            let ty_end = self.mark();
            self.expect(system, b")")?;
            if self.is(b"{") {
                let mut cl_cls = crate::cpp::state::NONE;
                if self.dialect.cpp {
                    let mut cl_ty = crate::cpp::support::Line::new();
                    self.cpp_copy(system, m, ty_end, &mut cl_ty)?;
                    cl_cls = self.cpp.class_unqualified(cl_ty.get());
                }
                self.wrap(system, m, b"(compound-literal ")?;
                self.write(system, b" ")?;
                self.compound_literal(system)?;
                self.write(system, b")")?;
                if cl_cls != crate::cpp::state::NONE {
                    self.cpp_operand(m, cl_cls, crate::cpp::state::Reach::Value);
                }
                while self.starts_postfix() {
                    self.postfix_suffix(system, m)?;
                }
                return Ok(());
            }
            self.wrap(system, m, b"(cast ")?;
            if address {
                self.write(system, b" (call __builtin_cheri_address_get ")?;
                self.cast_expression(system)?;
                return self.write(system, b"))");
            }
            self.write(system, b" ")?;
            self.cast_expression(system)?;
            self.write(system, b")")?;
            if self.dialect.cpp {
                self.cpp_cast_operand(system, m, m + 6, ty_end + 6)?;
            }
            return Ok(());
        }
        if self.is(b"{") {
            let saved_init = self.cpp.initialized;
            let saved_direct = self.cpp.direct;
            let saved_copying = self.cpp.copying;
            self.hold += 1;
            self.in_stmt_expr += 1;
            self.compound_statement(system)?;
            self.in_stmt_expr -= 1;
            self.hold -= 1;
            self.cpp.initialized = saved_init;
            self.cpp.direct = saved_direct;
            self.cpp.copying = saved_copying;
            if self.dialect.cpp {
                self.cpp_reanchor_operand(m);
            }
        } else {
            self.expression(system)?;
        }
        self.expect(system, b")")?;
        while self.starts_postfix() {
            self.postfix_suffix(system, m)?;
        }
        Ok(())
    }

    pub fn compound_literal(&mut self, system: &mut System) -> Result<(), Error> {
        self.expect(system, b"{")?;
        self.write(system, b"[")?;
        if !self.is(b"}") {
            self.initializer_list(system)?;
        }
        self.expect(system, b"}")?;
        self.write(system, b"]")
    }

    fn binary(
        &mut self,
        system: &mut System,
        operators: &Operators,
        next: fn(&mut Parser, &mut System) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let m = self.mark();
        next(self, system)?;
        loop {
            let head = match self.operator(operators) {
                Some(h) => h,
                None => return Ok(()),
            };
            if self.dialect.cpp && self.cpp_operator(system, m, next)? {
                continue;
            }
            let mut op_buf = [0u8; 4];
            let op_len = self.t.length.min(4);
            if self.dialect.cpp {
                op_buf[..op_len].copy_from_slice(&self.pp.text[..op_len]);
            }
            self.advance(system)?;
            self.wrap(system, m, head)?;
            self.write(system, b" ")?;
            let lazy = head == LOGICAL_AND[0].1 || head == LOGICAL_OR[0].1;
            if lazy {
                self.cpp.conditional += 1;
            }
            let rhs_start = self.mark();
            next(self, system)?;
            if self.dialect.cpp {
                let ro = self.cpp.operand;
                let rhs_end = self.mark();
                if ro.at == rhs_start
                    && ro.end == rhs_end
                    && ro.class != crate::cpp::state::NONE
                    && (ro.reach == crate::cpp::state::Reach::Value
                        || ro.reach == crate::cpp::state::Reach::Reference)
                {
                    if self.cpp_rhs_operator(
                        system,
                        m,
                        head.len() as u64,
                        &op_buf[..op_len],
                        rhs_start,
                        rhs_end,
                        ro.class,
                    )? {
                        if lazy {
                            self.cpp.conditional -= 1;
                        }
                        continue;
                    }
                    let _ = self.cpp_implicit_conversion(system, ro.class, rhs_start, rhs_end)?;
                }
            }
            if lazy {
                self.cpp.conditional -= 1;
            }
            self.write(system, b")")?;
        }
    }

    pub fn multiplicative_expression(&mut self, system: &mut System) -> Result<(), Error> {
        self.binary(system, &MULTIPLICATIVE, Parser::cast_expression)
    }

    pub fn additive_expression(&mut self, system: &mut System) -> Result<(), Error> {
        self.binary(system, &ADDITIVE, Parser::multiplicative_expression)
    }

    pub fn shift_expression(&mut self, system: &mut System) -> Result<(), Error> {
        self.binary(system, &SHIFT, Parser::additive_expression)
    }

    pub fn relational_expression(&mut self, system: &mut System) -> Result<(), Error> {
        self.binary(system, &RELATIONAL, Parser::shift_expression)
    }

    pub fn equality_expression(&mut self, system: &mut System) -> Result<(), Error> {
        self.binary(system, &EQUALITY, Parser::relational_expression)
    }

    pub fn and_expression(&mut self, system: &mut System) -> Result<(), Error> {
        self.binary(system, &AND, Parser::equality_expression)
    }

    pub fn exclusive_or_expression(&mut self, system: &mut System) -> Result<(), Error> {
        self.binary(system, &EXCLUSIVE_OR, Parser::and_expression)
    }

    pub fn inclusive_or_expression(&mut self, system: &mut System) -> Result<(), Error> {
        self.binary(system, &INCLUSIVE_OR, Parser::exclusive_or_expression)
    }

    pub fn logical_and_expression(&mut self, system: &mut System) -> Result<(), Error> {
        self.binary(system, &LOGICAL_AND, Parser::inclusive_or_expression)
    }

    pub fn logical_or_expression(&mut self, system: &mut System) -> Result<(), Error> {
        self.binary(system, &LOGICAL_OR, Parser::logical_and_expression)
    }

    pub fn conditional_expression(&mut self, system: &mut System) -> Result<(), Error> {
        let m = self.mark();
        self.logical_or_expression(system)?;
        if !self.is(b"?") {
            return Ok(());
        }
        self.advance(system)?;
        self.cpp.conditional += 1;
        if self.is(b":") {
            self.wrap(system, m, b"(elvis ")?;
        } else {
            self.wrap(system, m, b"(if ")?;
            self.write(system, b" ")?;
            self.expression(system)?;
        }
        self.expect(system, b":")?;
        self.write(system, b" ")?;
        self.nest()?;
        self.conditional_expression(system)?;
        self.depth -= 1;
        self.cpp.conditional -= 1;
        self.write(system, b")")
    }

    pub fn assignment_expression(&mut self, system: &mut System) -> Result<(), Error> {
        let m = self.mark();
        self.conditional_expression(system)?;
        if self.operator(&ASSIGNMENT).is_none() {
            return Ok(());
        }
        let lhs_o = self.cpp.operand;
        let lhs_end = self.mark();
        let lhs_is_class_val = lhs_o.at == m
            && lhs_o.end == lhs_end
            && lhs_o.class != crate::cpp::state::NONE
            && (lhs_o.reach == crate::cpp::state::Reach::Value
                || lhs_o.reach == crate::cpp::state::Reach::Reference);
        if self.dialect.cpp && self.cpp_assignment(system, m)? {
            return Ok(());
        }
        let mut lhs_type = crate::cpp::support::Line::new();
        let is_plain_eq = self.is(b"=");
        if self.dialect.cpp && is_plain_eq {
            let mut lhs_text = crate::cpp::support::Line::new();
            if self.cpp_copy(system, m, lhs_end, &mut lhs_text).is_ok() && !lhs_text.overflow {
                let _ = self.cpp_text_type(system, lhs_text.get(), false, &mut lhs_type);
            }
        }
        self.assignment_operator(system, m)?;
        self.write(system, b" ")?;
        self.nest()?;
        let rhs_start = self.mark();
        if self.dialect.cpp && is_plain_eq && self.is(b"{") && lhs_type.length > 0 {
            self.write(system, b"(compound-literal ")?;
            self.cpp_write_line(system, &lhs_type)?;
            self.write(system, b" ")?;
            self.initializer(system)?;
            self.write(system, b")")?;
        } else {
            self.assignment_expression(system)?;
        }
        self.depth -= 1;
        if self.dialect.cpp {
            let rhs_end = self.mark();
            let ro = self.cpp.operand;
            let rhs_is_class = ro.at == rhs_start
                && ro.end == rhs_end
                && ro.class != crate::cpp::state::NONE
                && (ro.reach == crate::cpp::state::Reach::Value
                    || ro.reach == crate::cpp::state::Reach::Reference);
            if !lhs_is_class_val {
                if rhs_is_class
                    && !self.cpp_implicit_conversion(system, ro.class, rhs_start, rhs_end)?
                {
                    let _ =
                        self.cpp_implicit_pointer_conversion(system, ro.class, rhs_start, rhs_end)?;
                }
            } else if is_plain_eq
                && !(rhs_is_class
                    && (ro.class == lhs_o.class || self.base_steps(ro.class, lhs_o.class) > 0))
            {
                let mut converted = false;
                if rhs_is_class {
                    converted = self.cpp_implicit_convert_to(
                        system,
                        ro.class,
                        lhs_o.class,
                        rhs_start,
                        rhs_end,
                    )?;
                }
                if !converted && self.cpp.class_at(lhs_o.class).construct {
                    let _ = self.cpp_implicit_construct(system, lhs_o.class, rhs_start)?;
                }
            }
        }
        self.write(system, b")")
    }

    pub fn assignment_operator(&mut self, system: &mut System, m: u64) -> Result<(), Error> {
        let head = match self.operator(&ASSIGNMENT) {
            Some(h) => h,
            None => return Err(self.expected(b"an assignment operator")),
        };
        self.advance(system)?;
        self.wrap(system, m, head)
    }

    pub fn expression(&mut self, system: &mut System) -> Result<(), Error> {
        let m = self.mark();
        self.assignment_expression(system)?;
        if !self.is(b",") {
            return Ok(());
        }
        self.wrap(system, m, b"(begin ")?;
        while self.is(b",") {
            self.advance(system)?;
            self.write(system, b" ")?;
            self.assignment_expression(system)?;
        }
        self.write(system, b")")
    }

    pub fn constant_expression(&mut self, system: &mut System) -> Result<(), Error> {
        self.conditional_expression(system)
    }

    fn constant(&mut self, system: &mut System) -> Result<(), Error> {
        let n = if self.t.length <= WORD {
            self.t.length
        } else {
            0
        };
        let mut text = [0u8; WORD];
        text[..n].copy_from_slice(&self.pp.text[..n]);
        let text = &text[..n];
        if self.t.kind == Kind::Character {
            let p = Literal::prefix(text);
            let plain_cpp = self.dialect.cpp && p == 0;
            let v = match Literal::character(text, plain_cpp && self.pp.signed_char) {
                Some(v) => v,
                None => {
                    return Err(Error::at(
                        b"X006",
                        &self.t,
                        &[b"invalid character constant"],
                    ));
                }
            };
            let ty: &[u8] = match (&text[..p], self.dialect.cpp) {
                (b"L", false) => b"int",
                (b"u", false) => b"unsigned-short",
                (b"U", false) => b"unsigned",
                (b"L", true) => b"wchar_t",
                (b"u8", true) => b"char8_t",
                (b"u", true) => b"char16_t",
                (b"U", true) => b"char32_t",
                (_, true) if v >= -128 && v < 256 => b"char",
                _ => b"int",
            };
            self.write(system, b"(the ")?;
            self.write(system, ty)?;
            self.write(system, b" ")?;
            if v < 0 {
                self.write(system, b"-")?;
            }
            self.write_number(system, v.unsigned_abs())?;
            self.advance(system)?;
            return self.write(system, b")");
        }
        if Literal::is_floating(text) {
            return self.floating(system, text);
        }
        if let Some((ty, digits)) = split_imaginary(text) {
            self.write(system, b"(complex-make (the ")?;
            self.write(system, ty)?;
            self.write(system, b" 0.0) (the ")?;
            self.write(system, ty)?;
            self.write(system, b" ")?;
            self.write(system, digits)?;
            self.write(system, b".0))")?;
            return self.advance(system);
        }
        let i = match Literal::integer(text) {
            Some(i) => i,
            None => {
                return Err(Error::at(
                    b"X006",
                    &self.t,
                    &[b"invalid integer constant `", text, b"`"],
                ));
            }
        };
        if i.overflow {
            return Err(Error::at(
                b"X006",
                &self.t,
                &[b"integer constant `", text, b"` is too large for any type"],
            ));
        }
        let ty = self.integer_type(i.value, i.radix != 10, i.unsigned, i.longs);
        self.write(system, b"(the ")?;
        self.write(system, ty)?;
        self.write(system, b" ")?;
        self.write_number(system, i.value)?;
        self.advance(system)?;
        self.write(system, b")")
    }

    fn integer_type(&self, v: u64, other_radix: bool, unsigned: bool, longs: u32) -> &'static [u8] {
        let long_max: u64 = if self.long64 {
            i64::MAX as u64
        } else {
            i32::MAX as u64
        };
        let ulong_max: u64 = if self.long64 {
            u64::MAX
        } else {
            u32::MAX as u64
        };
        if !unsigned {
            if longs == 0 && v <= i32::MAX as u64 {
                return b"int";
            }
            if longs == 0 && other_radix && v <= u32::MAX as u64 {
                return b"unsigned";
            }
            if longs <= 1 && v <= long_max {
                return b"long";
            }
            if longs <= 1 && other_radix && v <= ulong_max {
                return b"unsigned-long";
            }
            if v <= i64::MAX as u64 {
                return b"long-long";
            }
            if other_radix {
                return b"unsigned-long-long";
            }
            return b"unsigned-long-long";
        }
        if longs == 0 && v <= u32::MAX as u64 {
            return b"unsigned";
        }
        if longs <= 1 && v <= ulong_max {
            return b"unsigned-long";
        }
        b"unsigned-long-long"
    }

    fn floating(&mut self, system: &mut System, text: &[u8]) -> Result<(), Error> {
        let mut end = text.len();
        let mut ty: &[u8] = b"double";
        let mut imaginary = false;
        let mut s = 0;
        while s < 2 && end > 0 {
            match text[end - 1] {
                b'f' | b'F' if ty == b"double" => {
                    ty = b"float";
                    end -= 1;
                }
                b'l' | b'L' if ty == b"double" => {
                    ty = b"long-double";
                    end -= 1;
                }
                b'i' | b'I' | b'j' | b'J' if !imaginary => {
                    imaginary = true;
                    end -= 1;
                }
                _ => break,
            }
            s += 1;
        }
        let digits = &text[..end];
        if imaginary {
            self.write(system, b"(complex-make (the ")?;
            self.write(system, ty)?;
            self.write(system, b" 0.0) ")?;
        }
        self.write(system, b"(the ")?;
        self.write(system, ty)?;
        self.write(system, b" ")?;
        let hex = digits.len() > 1 && digits[0] == b'0' && (digits[1] == b'x' || digits[1] == b'X');
        if hex {
            self.write(system, b"(hex ")?;
            self.string(system, digits)?;
            self.write(system, b")")?;
        } else {
            let mut i = 0;
            let mut seen_point = false;
            if !digits.is_empty() && digits[0] == b'.' {
                self.write(system, b"0")?;
            }
            while i < digits.len() {
                let c = digits[i];
                if c == b'e' || c == b'E' {
                    if !seen_point {
                        self.write(system, b".0")?;
                        seen_point = true;
                    } else if i > 0 && digits[i - 1] == b'.' {
                        self.write(system, b"0")?;
                    }
                    self.write(system, b"e")?;
                } else {
                    if c == b'.' {
                        seen_point = true;
                    }
                    self.write(system, &[c])?;
                }
                i += 1;
            }
            if !seen_point {
                self.write(system, b".0")?;
            } else if !digits.is_empty() && digits[digits.len() - 1] == b'.' {
                self.write(system, b"0")?;
            }
            if digits.is_empty() || !(digits[0].is_ascii_digit() || digits[0] == b'.') {
                return Err(Error::at(b"X006", &self.t, &[b"invalid floating constant"]));
            }
        }
        self.advance(system)?;
        if imaginary {
            self.write(system, b"))")
        } else {
            self.write(system, b")")
        }
    }

    pub(crate) fn strings(&mut self, system: &mut System) -> Result<(), Error> {
        let start = self.mark();
        let mut prefix = [0u8; 2];
        let mut prefix_length = 0;
        let mut text = true;
        while self.t.kind == Kind::StringLiteral {
            let n = self.t.length;
            let p = Literal::prefix(&self.pp.text[..n]);
            if p > 0 {
                if prefix_length > 0 && prefix[..prefix_length] != self.pp.text[..p] {
                    return Err(Error::at(
                        b"X006",
                        &self.t,
                        &[b"string literals with different prefixes cannot be joined"],
                    ));
                }
                prefix[..p].copy_from_slice(&self.pp.text[..p]);
                prefix_length = p;
            }
            let mut at = p + 1;
            while at + 1 < n {
                let escaped = self.pp.text[at] == b'\\';
                let ucn = escaped
                    && at + 1 < n
                    && (self.pp.text[at + 1] == b'u' || self.pp.text[at + 1] == b'U');
                let c = match Literal::escape(&self.pp.text[..n], &mut at) {
                    Some(c) => c,
                    None => {
                        return Err(Error::at(
                            b"X006",
                            &self.t,
                            &[b"invalid escape sequence in string literal"],
                        ));
                    }
                };
                if ucn {
                    let valid = (c >= 0xA0 || c == 0x24 || c == 0x40 || c == 0x60)
                        && !(c >= 0xD800 && c <= 0xDFFF)
                        && c <= 0x10FFFF;
                    if !valid {
                        return Err(Error::at(
                            b"X006",
                            &self.t,
                            &[b"invalid universal character name in string literal"],
                        ));
                    }
                    self.utf8(system, c)?;
                } else if p == 0 || (p == 2) {
                    if escaped || c < 0x80 {
                        if c > 0xFF {
                            return Err(Error::at(
                                b"X006",
                                &self.t,
                                &[b"escape sequence out of range"],
                            ));
                        }
                        if c >= 0x80 || (c < 0x20 && c != 9 && c != 10 && c != 13) || c == 0x7f {
                            text = false;
                        }
                        self.write(system, &[c as u8])?;
                    } else {
                        self.utf8(system, c)?;
                    }
                } else {
                    self.utf8(system, c)?;
                }
            }
            self.advance(system)?;
        }
        let end = self.mark();
        let head: &[u8] = match &prefix[..prefix_length] {
            b"L" => b"(wide ",
            b"u8" => b"(utf8 ",
            b"u" => b"(utf16 ",
            b"U" => b"(utf32 ",
            _ => b"",
        };
        self.write(system, head)?;
        let mut chunk = [0u8; 256];
        let mut at = start;
        if text {
            self.write(system, b"\"")?;
        } else {
            self.write(system, b"(byte-array [")?;
        }
        let mut first = true;
        while at < end {
            let got = self.out.copy(system, at, &mut chunk)?;
            let m = if (got as u64) > end - at {
                (end - at) as usize
            } else {
                got
            };
            let mut k = 0;
            while k < m {
                let b = chunk[k];
                if !text {
                    if !first {
                        self.write(system, b" ")?;
                    }
                    self.write_number(system, b as u64)?;
                } else if b == b'"' || b == b'\\' {
                    self.write(system, &[b'\\', b])?;
                } else if b == b'\n' {
                    self.write(system, b"\\n")?;
                } else if b == b'\t' {
                    self.write(system, b"\\t")?;
                } else if b == b'\r' {
                    self.write(system, b"\\r")?;
                } else {
                    self.write(system, &[b])?;
                }
                first = false;
                k += 1;
            }
            at += m as u64;
        }
        self.write(system, if text { b"\"" } else { b"])" })?;
        if !head.is_empty() {
            self.write(system, b")")?;
        }
        self.out.remove(system, start, end)?;
        if self.dialect.cpp
            && !self.t.space
            && self.t.kind == Kind::Identifier
            && (self.text() == b"s" || self.text() == b"sv")
        {
            self.advance(system)?;
        }
        Ok(())
    }

    fn utf8(&mut self, system: &mut System, c: u32) -> Result<(), Error> {
        let mut b = [0u8; 4];
        let n = if c < 0x80 {
            b[0] = c as u8;
            1
        } else if c < 0x800 {
            b[0] = 0xC0 | (c >> 6) as u8;
            b[1] = 0x80 | (c & 0x3F) as u8;
            2
        } else if c < 0x10000 {
            b[0] = 0xE0 | (c >> 12) as u8;
            b[1] = 0x80 | ((c >> 6) & 0x3F) as u8;
            b[2] = 0x80 | (c & 0x3F) as u8;
            3
        } else {
            b[0] = 0xF0 | (c >> 18) as u8;
            b[1] = 0x80 | ((c >> 12) & 0x3F) as u8;
            b[2] = 0x80 | ((c >> 6) & 0x3F) as u8;
            b[3] = 0x80 | (c & 0x3F) as u8;
            4
        };
        self.write(system, &b[..n])
    }
}

fn split_imaginary(text: &[u8]) -> Option<(&'static [u8], &[u8])> {
    let mut end = text.len();
    let mut ty: &'static [u8] = b"double";
    let mut imag = false;
    let mut s = 0;
    while s < 2 && end > 0 {
        match text[end - 1] {
            b'f' | b'F' if ty == b"double" => {
                ty = b"float";
                end -= 1;
            }
            b'l' | b'L' if ty == b"double" => {
                ty = b"long-double";
                end -= 1;
            }
            b'i' | b'I' | b'j' | b'J' if !imag => {
                imag = true;
                end -= 1;
            }
            _ => break,
        }
        s += 1;
    }
    if !imag || end == 0 {
        return None;
    }
    let mut i = 0;
    while i < end {
        if !text[i].is_ascii_digit() {
            return None;
        }
        i += 1;
    }
    Some((ty, &text[..end]))
}
