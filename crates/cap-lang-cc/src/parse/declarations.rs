// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::parser::Parser;
use crate::error::Error;
use crate::lex::keyword::Keyword;
use crate::lex::kind::Kind;
use crate::lex::token::{NO_NAME, Token, WORD};
use cap_common::system::system::System;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Specifiers {
    pub start: u64,
    pub type_start: u64,
    pub end: u64,
    pub typedef: bool,
    pub static_: bool,
    pub any: bool,
    pub written: bool,
    pub anonymous: bool,
    pub ms_anonymous: bool,
    pub void: u8,
    pub char: u8,
    pub short: u8,
    pub int: u8,
    pub long: u8,
    pub float: u8,
    pub double: u8,
    pub signed: u8,
    pub unsigned: u8,
    pub bool: u8,
    pub complex: u8,
    pub imaginary: u8,
    pub int128: u8,
    pub intcap: u8,
    pub auto_type: u8,
    pub constant: bool,
    pub volatile: bool,
    pub restrict: bool,
    pub sealed_cap: bool,
    pub atomic: bool,
}

impl Specifiers {
    pub(crate) fn new(start: u64) -> Specifiers {
        Specifiers {
            start,
            type_start: start,
            end: start,
            typedef: false,
            static_: false,
            any: false,
            written: false,
            anonymous: false,
            ms_anonymous: false,
            void: 0,
            char: 0,
            short: 0,
            int: 0,
            long: 0,
            float: 0,
            double: 0,
            signed: 0,
            unsigned: 0,
            bool: 0,
            complex: 0,
            imaginary: 0,
            int128: 0,
            intcap: 0,
            auto_type: 0,
            constant: false,
            volatile: false,
            restrict: false,
            sealed_cap: false,
            atomic: false,
        }
    }

    pub(crate) fn has_type(&self) -> bool {
        self.written
            || self.void
                + self.char
                + self.short
                + self.int
                + self.long
                + self.float
                + self.double
                + self.signed
                + self.unsigned
                + self.bool
                + self.complex
                + self.imaginary
                + self.int128
                + self.intcap
                + self.auto_type
                > 0
    }

    fn name(&self) -> Option<&'static [u8]> {
        let bases = self.void
            + self.char
            + self.int128
            + self.intcap
            + self.float
            + self.double
            + self.bool
            + self.auto_type
            + self.written as u8;
        if bases > 1
            || self.int > 1
            || self.short > 1
            || self.signed + self.unsigned > 1
            || self.long > 2
            || (self.complex > 0 && self.imaginary > 0)
        {
            return None;
        }
        let integer = self.void + self.float + self.double + self.bool + self.auto_type == 0;
        if (self.signed + self.unsigned + self.short > 0 || self.long > 0 && self.double == 0)
            && !integer
        {
            return None;
        }
        if self.short > 0 && (self.long > 0 || self.char > 0 || self.int128 > 0) {
            return None;
        }
        if self.char > 0 && (self.long > 0 || self.int > 0) {
            return None;
        }
        if self.int128 + self.intcap > 0 && (self.long > 0 || self.int > 0 || self.short > 0) {
            return None;
        }
        let u = self.unsigned > 0;
        Some(if self.void > 0 {
            b"void"
        } else if self.bool > 0 {
            b"_Bool"
        } else if self.auto_type > 0 {
            b"__auto_type"
        } else if self.float > 0 {
            b"float"
        } else if self.double > 0 {
            if self.long > 1 {
                return None;
            }
            if self.long == 1 {
                b"long-double"
            } else {
                b"double"
            }
        } else if self.char > 0 {
            if u {
                b"unsigned-char"
            } else if self.signed > 0 {
                b"signed-char"
            } else {
                b"char"
            }
        } else if self.int128 > 0 {
            if u { b"unsigned-__int128" } else { b"__int128" }
        } else if self.intcap > 0 {
            if u { b"unsigned-__intcap" } else { b"__intcap" }
        } else if self.short > 0 {
            if u { b"unsigned-short" } else { b"short" }
        } else if self.long == 2 {
            if u {
                b"unsigned-long-long"
            } else {
                b"long-long"
            }
        } else if self.long == 1 {
            if u { b"unsigned-long" } else { b"long" }
        } else if u {
            b"unsigned"
        } else if self.complex > 0 || self.imaginary > 0 {
            b"double"
        } else {
            b"int"
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Name {
    pub text: [u8; WORD],
    pub length: usize,
    pub index: u32,
    pub given: bool,
    pub token: Token,
}

impl Name {
    pub(crate) fn new() -> Name {
        Name {
            text: [0; WORD],
            length: 0,
            index: NO_NAME,
            given: false,
            token: Token::new(Kind::End),
        }
    }

    pub(crate) fn spelling(&self) -> &[u8] {
        if self.given {
            &self.text[..self.length]
        } else {
            b"_"
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    None,
    Storage,
    Type,
    Qualifier,
    Function,
    Alignment,
    Attribute,
}

impl Parser {
    fn part(&self, s: &Specifiers, full: bool) -> Part {
        if self.t.kind == Kind::TypedefName
            || (self.dialect.cpp
                && (self.cpp_type_word()
                    || (self.t.kind == Kind::Identifier
                        && self.cpp.qualified.found
                        && ((self.cpp.qualified.class != crate::cpp::state::NONE
                            && (self
                                .cpp
                                .member_typedef_visible(self.cpp.qualified.class, self.text())
                                != crate::cpp::state::NONE
                                || self.cpp.nested_class_visible(
                                    self.cpp.qualified.class,
                                    self.text(),
                                ) != crate::cpp::state::NONE))
                            || (self.cpp.qualified.class == crate::cpp::state::NONE
                                && self.cpp.generic
                                && self.cpp.in_param_spec
                                && !self.cpp.in_pattern)))))
        {
            return if s.has_type() { Part::None } else { Part::Type };
        }
        if self.is_imaginary() {
            return Part::Type;
        }
        if self.is(b"[[") {
            return Part::Attribute;
        }
        if self.t.kind != Kind::Keyword {
            return Part::None;
        }
        match self.t.keyword {
            Keyword::Auto if self.dialect.cpp => Part::Type,
            Keyword::Typedef
            | Keyword::Extern
            | Keyword::Static
            | Keyword::ThreadLocal
            | Keyword::Auto
            | Keyword::Register => {
                if full {
                    Part::Storage
                } else {
                    Part::None
                }
            }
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
            | Keyword::AutoType
            | Keyword::Struct
            | Keyword::Union
            | Keyword::Enum
            | Keyword::Typeof => Part::Type,
            Keyword::IntcapT | Keyword::UintcapT => {
                if s.has_type() {
                    Part::None
                } else {
                    Part::Type
                }
            }
            Keyword::Const
            | Keyword::Restrict
            | Keyword::Volatile
            | Keyword::Atomic
            | Keyword::CheriCast => Part::Qualifier,
            Keyword::Inline | Keyword::Noreturn => {
                if full {
                    Part::Function
                } else {
                    Part::None
                }
            }
            Keyword::Alignas => Part::Alignment,
            Keyword::Attribute => Part::Attribute,
            _ => Part::None,
        }
    }

    pub(crate) fn starts_declaration(&self) -> bool {
        let s = Specifiers::new(0);
        self.part(&s, true) != Part::None || self.is_keyword(Keyword::StaticAssert)
    }

    pub(crate) fn starts_attribute(&self) -> bool {
        self.is_keyword(Keyword::Attribute) || self.is(b"[[")
    }

    fn starts_declarator(&self) -> bool {
        self.is(b"*")
            || self.is(b"(")
            || self.is(b"[")
            || self.is_name()
            || (self.dialect.cpp && (self.is(b"&") || self.is(b"&&")))
    }

    fn specifiers(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
        full: bool,
    ) -> Result<(), Error> {
        loop {
            if full && self.dialect.cpp && self.constexpr_specifier(system)? {
                s.any = true;
                continue;
            }
            if self.dialect.cpp && !s.has_type() && self.is(b":") {
                let before = self.mark();
                if self.cpp_type_specifier(system, s)? {
                    s.any = true;
                    s.type_start = before;
                    continue;
                }
            }
            let part = self.part(s, full);
            if part == Part::None {
                break;
            }
            s.any = true;
            let before = self.mark();
            let had = s.written;
            match part {
                Part::Storage => self.storage_class_specifier(system, s)?,
                Part::Type => self.type_specifier(system, s)?,
                Part::Qualifier => self.type_qualifier(system, s)?,
                Part::Function => self.function_specifier(system)?,
                Part::Alignment => self.alignment_specifier(system)?,
                _ => self.attribute_specifier(system)?,
            }
            if !had && s.written {
                s.type_start = before;
            } else if self.mark() > before && s.type_start < before {
                let length = self.mark() - before;
                self.move_to(system, s.type_start, before)?;
                s.type_start += length;
            } else if !s.written {
                s.type_start = self.mark();
            }
        }
        if !s.any {
            return Err(self.expected(b"declaration specifiers"));
        }
        if !s.written {
            s.type_start = self.mark();
            let name = match s.name() {
                Some(n) => n,
                None => {
                    return Err(Error::at(
                        b"X006",
                        &self.t,
                        &[b"two or more data types in declaration specifiers"],
                    ));
                }
            };
            self.write(system, name)?;
        } else if s.name() != Some(b"int")
            || s.int > 0
            || s.long > 0
            || s.unsigned > 0
            || s.signed > 0
            || s.short > 0
        {
            return Err(Error::at(
                b"X006",
                &self.t,
                &[b"two or more data types in declaration specifiers"],
            ));
        }
        let t = s.type_start;
        if s.complex > 0 {
            self.wrap(system, t, b"(complex ")?;
            self.write(system, b")")?;
        } else if s.imaginary > 0 {
            self.wrap(system, t, b"(imaginary ")?;
            self.write(system, b")")?;
        }
        let wraps: [(bool, &[u8]); 4] = [
            (s.atomic, b"(atomic "),
            (s.restrict, b"(restrict "),
            (s.volatile, b"(volatile "),
            (s.constant, b"(const "),
        ];
        let mut i = 0;
        while i < wraps.len() {
            if wraps[i].0 {
                self.wrap(system, t, wraps[i].1)?;
                self.write(system, b")")?;
            }
            i += 1;
        }
        s.end = self.mark();
        Ok(())
    }

    pub(crate) fn map(&mut self, system: &mut System, from: u64, to: u64) -> Result<u64, Error> {
        if from >= to {
            return Ok(to);
        }
        self.out.remove(system, from, from + 2)?;
        self.out.insert(system, from, b"{")?;
        self.out.insert(system, to - 1, b"}")?;
        Ok(to)
    }

    pub fn declaration(&mut self, system: &mut System) -> Result<(), Error> {
        if self.is_keyword(Keyword::StaticAssert) {
            return self.static_assert_declaration(system);
        }
        let mut s = Specifiers::new(self.mark());
        self.declaration_specifiers(system, &mut s)?;
        if !self.is(b";") {
            self.init_declarator_list(system, &s)?;
        }
        self.expect(system, b";")?;
        self.out.remove(system, s.start, s.end)
    }

    pub fn declaration_specifiers(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
    ) -> Result<(), Error> {
        self.specifiers(system, s, true)
    }

    pub fn init_declarator_list(
        &mut self,
        system: &mut System,
        s: &Specifiers,
    ) -> Result<(), Error> {
        self.init_declarator(system, s)?;
        while self.is(b",") {
            self.advance(system)?;
            self.write(system, b"\n")?;
            self.init_declarator(system, s)?;
        }
        Ok(())
    }

    pub fn init_declarator(
        &mut self,
        system: &mut System,
        s: &Specifiers,
    ) -> Result<(u64, bool), Error> {
        let c = self.mark();
        if self.dialect.cpp {
            self.cpp.direct = false;
        }
        if self.dialect.cpp
            && s.auto_type > 0
            && self.scope.depth > 0
            && self.cpp_structured_binding(system, s)?
        {
            return Ok((c, false));
        }
        self.out.duplicate(system, s.type_start, s.end)?;
        let n = self.mark() - c;
        let mut name = Name::new();
        self.declarator(system, c, n, &mut name)?;
        let type_end = self.mark();
        if self.dialect.cpp {
            self.cpp_declared(system, &name, c, type_end, s)?;
        } else if s.typedef && name.given {
            let _ = self.cpp_typedef(system, name.spelling(), &name.token, c, type_end);
        }
        if self.is_keyword(Keyword::Asm) {
            self.asm_label(system)?;
            if name.given {
                let id = self.pp.intern(system, name.spelling())?;
                self.cpp.note_asm_label(id);
            }
        }
        while self.starts_attribute() {
            self.attribute_specifier(system)?;
        }
        let entries_end = self.mark();
        if name.given {
            self.declare(system, name.spelling(), name.index, s.typedef)?;
        }
        let mut head = [0u8; 8];
        self.out.copy(system, c, &mut head[..4])?;
        let function = &head[..4] == b"(fn " && !s.typedef;
        let hoist_static = self.dialect.cpp
            && self.scope.depth > 0
            && !s.typedef
            && !function
            && s.static_
            && name.given
            && !self.cpp.dependent
            && self.cpp.variable_count > 0
            && (self.is(b";") || self.is(b",") || self.is(b"=") || self.cpp.direct);
        let h0 = self.mark();
        let word: &[u8] = if s.typedef {
            b"(deftype "
        } else if function {
            b"(declare "
        } else if self.scope.depth == 0 || hoist_static {
            b"(def "
        } else {
            b"(local "
        };
        self.write(system, word)?;
        if hoist_static {
            self.cpp.temporaries += 1;
            let mut sym = crate::cpp::support::Line::new();
            sym.put(b"__cap_static_");
            sym.number(self.cpp.temporaries);
            let span = self.cpp_put(system, sym.get())?;
            let vi = self.cpp.variable_count - 1;
            self.cpp.variables[vi].static_symbol = span;
            self.write(system, sym.get())?;
        } else if self.dialect.cpp && !function {
            self.cpp_item_name(system, name.spelling(), !s.typedef)?;
        } else {
            self.write(system, name.spelling())?;
        }
        self.write(system, b" ")?;
        let m0 = self.mark();
        self.out.duplicate(system, s.start, s.type_start)?;
        self.out.duplicate(system, type_end, entries_end)?;
        if self.dialect.cpp && name.given {
            self.cpp_item_entries(system, name.spelling(), function, s.typedef, m0)?;
            if hoist_static {
                let mut ce = crate::cpp::support::Line::new();
                self.cpp_specifier_entry(&mut ce);
                if ce.length > 0 {
                    self.write(system, ce.get())?;
                }
            }
        }
        let m1 = self.mark();
        let m1 = self.map(system, m0, m1)?;
        if m1 > m0 {
            self.write(system, b" ")?;
        }
        let head_length = self.mark() - h0;
        self.out.remove(system, type_end, entries_end)?;
        let end = self.mark();
        self.out.rotate(system, c, end - head_length, end)?;
        if function {
            let at = c + head_length;
            self.out.remove(system, at, at + 4)?;
            let mut brace = [0u8; 1];
            self.out.copy(system, at, &mut brace)?;
            if brace[0] == b'{' && m1 > m0 {
                self.out.remove(system, at - 2, at + 1)?;
                self.out.insert(system, at - 2, b", ")?;
            }
            if self.is(b"=") {
                if self.dialect.cpp {
                    self.advance(system)?;
                    if self.t.kind == Kind::Identifier && self.text() == b"delete" {
                        self.advance(system)?;
                        self.out.truncate(c);
                        return Ok((c, true));
                    }
                    if self.is_keyword(Keyword::Default) {
                        self.advance(system)?;
                        self.cpp_function_declared(system, c, &name)?;
                        return Ok((c, true));
                    }
                }
                return Err(Error::at(
                    b"X006",
                    &self.t,
                    &[
                        b"function `",
                        name.spelling(),
                        b"` is initialized like a variable",
                    ],
                ));
            }
            if self.dialect.cpp {
                self.cpp_function_declared(system, c, &name)?;
            }
            if name.given
                && (!self.dialect.cpp
                    || self.cpp.c_linkage
                    || (self.cpp.namespace == crate::cpp::state::GLOBAL
                        && self
                            .cpp
                            .qualified_c_fn(crate::cpp::state::GLOBAL, name.spelling())))
            {
                self.oracle_mangled(system, c, &name)?;
            }
            return Ok((c, true));
        }
        if self.is(b"=") {
            self.advance(system)?;
            if self.dialect.cpp
                && !hoist_static
                && self.is(b"{")
                && self.cpp_direct_braced(system, &name)?
            {
                self.cpp.initialized = false;
            } else if hoist_static
                && !self.is(b"{")
                && !self.cpp.evaluation.folded
                && self.cpp.evaluation.specifier != crate::cpp::evaluate::CONSTEXPR
                && self.cpp.variable_count > 0
                && self.cpp.variables[self.cpp.variable_count - 1].class != crate::cpp::state::NONE
            {
                let vi = self.cpp.variable_count - 1;
                let sym_span = self.cpp.variables[vi].static_symbol;
                self.write(system, b")")?;
                self.mark_hoist_mutable(system, c)?;
                self.hoist(system, c)?;
                let mut sym = crate::cpp::support::Line::new();
                self.cpp_get(system, sym_span, &mut sym)?;
                self.emit_static_guard_open(system)?;
                self.write(system, b"(set! ")?;
                self.write(system, sym.get())?;
                self.write(system, b" ")?;
                let start = self.mark();
                self.cpp_full_open()?;
                self.initializer(system)?;
                self.cpp.initialized = true;
                self.cpp_initialized(system, &name, start, true)?;
                self.write(system, b")))")?;
                return Ok((c, false));
            } else {
                self.write(system, b" ")?;
                let start = self.mark();
                let full = self.dialect.cpp;
                if full {
                    self.cpp_full_open()?;
                }
                let saved_folded = self.cpp.evaluation.folded;
                let saved_non_scalar = self.cpp.evaluation.non_scalar;
                let saved_fold = self.cpp.evaluation.fold;
                let saved_last_struct = self.cpp.evaluation.last_struct;
                let saved_last_array_len = self.cpp.evaluation.last_array_len;
                let saved_specifier = self.cpp.evaluation.specifier;
                self.initializer(system)?;
                if self.dialect.cpp {
                    if saved_folded && !self.cpp.evaluation.folded {
                        self.cpp.evaluation.folded = saved_folded;
                        self.cpp.evaluation.non_scalar = saved_non_scalar;
                        self.cpp.evaluation.fold = saved_fold;
                        self.cpp.evaluation.last_struct = saved_last_struct;
                        self.cpp.evaluation.last_array_len = saved_last_array_len;
                        self.cpp.evaluation.specifier = saved_specifier;
                    }
                    self.cpp.initialized = true;
                    self.cpp_initialized(system, &name, start, full)?;
                }
                if hoist_static && self.cpp.variable_count > 0 {
                    let init_end = self.mark();
                    let mut init_copy = crate::cpp::support::Line::new();
                    self.cpp_copy(system, start, init_end, &mut init_copy)?;
                    let ib = init_copy.get();
                    let is_runtime = !init_copy.overflow
                        && (crate::cpp::declarations::find(ib, b"(call ").is_some()
                            || crate::cpp::declarations::find(ib, b"(new ").is_some());
                    if is_runtime {
                        if saved_specifier == crate::cpp::evaluate::CONSTEXPR {
                            let mut hbuf = crate::cpp::support::Line::new();
                            let hlen = (start - c).min(crate::cpp::support::LINE as u64);
                            self.cpp_copy(system, c, c + hlen, &mut hbuf)?;
                            if let Some(sp) =
                                crate::cpp::declarations::find(hbuf.get(), b":static true, ")
                            {
                                self.out.remove(system, c + sp as u64, c + sp as u64 + 14)?;
                            } else if let Some(sp) =
                                crate::cpp::declarations::find(hbuf.get(), b", :static true")
                            {
                                self.out.remove(system, c + sp as u64, c + sp as u64 + 14)?;
                            } else if let Some(sp) =
                                crate::cpp::declarations::find(hbuf.get(), b"{:static true} ")
                            {
                                self.out.remove(system, c + sp as u64, c + sp as u64 + 15)?;
                            }
                            self.out.remove(system, c, c + 5)?;
                            self.out.insert(system, c, b"(local ")?;
                            self.write(system, b")")?;
                            return Ok((c, false));
                        }
                        let vi = self.cpp.variable_count - 1;
                        let sym_span = self.cpp.variables[vi].static_symbol;
                        self.out.truncate(start - 1);
                        let mut def_head = crate::cpp::support::Line::new();
                        self.cpp_copy(system, c, start - 1, &mut def_head)?;
                        if !def_head.overflow && def_head.get().ends_with(b"__auto_type") {
                            let mut deduced = crate::cpp::support::Line::new();
                            let vty = self.cpp.variables[vi].ty;
                            let vcls = self.cpp.variables[vi].class;
                            if vty.1 > vty.0 {
                                self.cpp_get(system, vty, &mut deduced)?;
                            } else if vcls != crate::cpp::state::NONE {
                                deduced.put(self.cpp.class_at(vcls).lisp());
                            }
                            let mut db = deduced.get();
                            while db.starts_with(b"(const ") && db.ends_with(b")") {
                                db = &db[7..db.len() - 1];
                            }
                            if !deduced.overflow && !db.is_empty() && db != b"__auto_type" {
                                let new_end = (start - 1) - 11;
                                self.out.truncate(new_end);
                                self.write(system, db)?;
                            }
                        }
                        self.write(system, b")")?;
                        self.mark_hoist_mutable(system, c)?;
                        self.hoist(system, c)?;
                        let mut sym = crate::cpp::support::Line::new();
                        self.cpp_get(system, sym_span, &mut sym)?;
                        self.emit_static_guard_open(system)?;
                        self.write(system, b"(set! ")?;
                        self.write(system, sym.get())?;
                        self.write(system, b" ")?;
                        self.write(system, ib)?;
                        self.write(system, b")))")?;
                        return Ok((c, false));
                    }
                }
            }
        } else if self.dialect.cpp && self.is(b"{") {
            if !self.cpp_direct_braced(system, &name)? {
                self.write(system, b" ")?;
                let start = self.mark();
                let full = self.scope.depth > 0;
                if full {
                    self.cpp_full_open()?;
                }
                if self.scope.depth == 0 || self.cpp_last_is_aggregate() {
                    self.initializer(system)?;
                } else {
                    self.advance(system)?;
                    if self.is(b"}") {
                        self.write(system, b"0")?;
                    } else {
                        self.assignment_expression(system)?;
                    }
                    self.expect(system, b"}")?;
                }
                self.cpp.initialized = true;
                self.cpp_initialized(system, &name, start, full)?;
            }
        } else if self.dialect.cpp && self.cpp.direct {
            self.cpp_direct_scalar_init(system, &name)?;
        }
        self.write(system, b")")?;
        if hoist_static {
            let needs_ctor = self.cpp.direct || {
                if self.cpp.variable_count > 0 {
                    let v = self.cpp.variables[self.cpp.variable_count - 1];
                    v.reach == crate::cpp::state::Reach::Value
                        && v.class != crate::cpp::state::NONE
                        && self.cpp.class_at(v.class).construct
                        && !self.cpp.initialized
                } else {
                    false
                }
            };
            if needs_ctor {
                self.mark_hoist_mutable(system, c)?;
            }
            self.hoist(system, c)?;
            if needs_ctor {
                self.emit_static_guard_open(system)?;
                self.cpp_constructed(system, &name)?;
                self.write(system, b"))")?;
            } else {
                self.write(system, b"(begin)")?;
            }
            return Ok((c, false));
        }
        if self.dialect.cpp {
            if self.scope.depth == 0 {
                let mut is_extern = false;
                if s.type_start > s.start {
                    let mut abuf = crate::cpp::support::Line::new();
                    let _ = self.cpp_copy(system, s.start, s.type_start, &mut abuf);
                    if crate::cpp::declarations::find(abuf.get(), b":extern true").is_some() {
                        is_extern = true;
                    }
                }
                if !s.typedef && !is_extern && !s.constant {
                    self.cpp_global_constructed(system, &name)?;
                } else {
                    self.cpp_constructed(system, &name)?;
                }
            } else {
                self.cpp_constructed(system, &name)?;
            }
        }
        Ok((c, false))
    }

    fn emit_static_guard_open(&mut self, system: &mut System) -> Result<(), Error> {
        self.cpp.temporaries += 1;
        let n = self.cpp.temporaries;
        let g0 = self.mark();
        let mut gdef = crate::cpp::support::Line::new();
        gdef.put(b"(def __cap_guard_");
        gdef.number(n);
        gdef.put(b" {:static true} int 0)");
        self.write(system, gdef.get())?;
        self.hoist(system, g0)?;
        let mut cond = crate::cpp::support::Line::new();
        cond.put(b"(if (eq __cap_guard_");
        cond.number(n);
        cond.put(b" 0) (begin (set! __cap_guard_");
        cond.number(n);
        cond.put(b" 1) ");
        self.write(system, cond.get())
    }

    fn mark_hoist_mutable(&mut self, system: &mut System, c: u64) -> Result<(), Error> {
        let end = self.mark();
        let len = (end - c).min(512) as usize;
        let mut buf = [0u8; 512];
        self.out.copy(system, c, &mut buf[..len])?;
        if len >= 5 && &buf[..5] == b"(def " {
            let mut i = 5usize;
            while i < len && buf[i] != b' ' && buf[i] != b')' {
                i += 1;
            }
            if i < len && buf[i] == b' ' {
                let after_name = i + 1;
                if after_name < len && buf[after_name] == b'{' {
                    let mut depth = 0u32;
                    let mut j = after_name;
                    while j < len {
                        if buf[j] == b'{' {
                            depth += 1;
                        } else if buf[j] == b'}' {
                            depth -= 1;
                            if depth == 0 {
                                if let Some(pos) = crate::cpp::declarations::find(
                                    &buf[after_name..j],
                                    b":cpp/constexpr ",
                                ) {
                                    let ks = after_name + pos;
                                    let mut ke = ks + 15;
                                    if ke < j && buf[ke] == b'"' {
                                        ke += 1;
                                        while ke < j && buf[ke] != b'"' {
                                            ke += 1;
                                        }
                                        if ke < j {
                                            ke += 1;
                                        }
                                    }
                                    let mut rs = ks;
                                    let mut re = ke;
                                    if rs >= after_name + 2 && &buf[rs - 2..rs] == b", " {
                                        rs -= 2;
                                    } else if re + 2 <= j && &buf[re..re + 2] == b", " {
                                        re += 2;
                                    }
                                    self.out.remove(system, c + rs as u64, c + re as u64)?;
                                }
                                break;
                            }
                        }
                        j += 1;
                    }
                }
            }
        }
        let end2 = self.mark();
        let len2 = (end2 - c).min(512) as usize;
        self.out.copy(system, c, &mut buf[..len2])?;
        if len2 >= 5 && &buf[..5] == b"(def " {
            let mut i = 5usize;
            while i < len2 && buf[i] != b' ' && buf[i] != b')' {
                i += 1;
            }
            if i < len2 && buf[i] == b' ' {
                i += 1;
                if i < len2 && buf[i] == b'{' {
                    let mut depth = 0u32;
                    while i < len2 {
                        if buf[i] == b'{' {
                            depth += 1;
                        } else if buf[i] == b'}' {
                            depth -= 1;
                            if depth == 0 {
                                i += 1;
                                break;
                            }
                        }
                        i += 1;
                    }
                    if i < len2 && buf[i] == b' ' {
                        i += 1;
                    }
                }
                if i + 7 <= len2 && &buf[i..i + 7] == b"(const " {
                    let mut depth = 0u32;
                    let mut j = i;
                    while j < len2 {
                        if buf[j] == b'(' {
                            depth += 1;
                        } else if buf[j] == b')' {
                            depth -= 1;
                            if depth == 0 {
                                self.out.remove(system, c + j as u64, c + j as u64 + 1)?;
                                self.out.remove(system, c + i as u64, c + i as u64 + 7)?;
                                break;
                            }
                        }
                        j += 1;
                    }
                }
            }
        }
        Ok(())
    }

    pub fn asm_label(&mut self, system: &mut System) -> Result<(), Error> {
        self.advance(system)?;
        self.expect(system, b"(")?;
        if self.t.kind != Kind::StringLiteral {
            return Err(self.expected(b"a string literal"));
        }
        self.write(system, b", :asm ")?;
        self.strings(system)?;
        self.expect(system, b")")
    }

    pub fn storage_class_specifier(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
    ) -> Result<(), Error> {
        let entry: &[u8] = match self.t.keyword {
            Keyword::Typedef => {
                s.typedef = true;
                b""
            }
            Keyword::Extern => b", :extern true",
            Keyword::Static => {
                s.static_ = true;
                b", :static true"
            }
            Keyword::ThreadLocal => b", :thread-local true",
            Keyword::Register => b", :register true",
            _ => b"",
        };
        let m = self.mark();
        self.write(system, entry)?;
        self.advance(system)?;
        if self.dialect.cpp && self.t.kind == Kind::StringLiteral && m < self.mark() {
            return self.linkage_specification(system, m);
        }
        Ok(())
    }

    pub fn type_specifier(&mut self, system: &mut System, s: &mut Specifiers) -> Result<(), Error> {
        if self.dialect.cpp && self.cpp_type_specifier(system, s)? {
            return Ok(());
        }
        if self.t.kind == Kind::TypedefName {
            self.write_token(system)?;
            s.written = true;
            if !self.dialect.cpp {
                s.ms_anonymous = true;
            }
            return self.advance(system);
        }
        if self.is_imaginary() {
            s.imaginary += 1;
            return self.advance(system);
        }
        match self.t.keyword {
            Keyword::Struct | Keyword::Union => return self.struct_or_union_specifier(system, s),
            Keyword::Enum => return self.enum_specifier(system, s),
            Keyword::Typeof => return self.typeof_specifier(system, s),
            Keyword::Void => s.void += 1,
            Keyword::Char => s.char += 1,
            Keyword::Short => s.short += 1,
            Keyword::Int => s.int += 1,
            Keyword::Long => s.long += 1,
            Keyword::Float => s.float += 1,
            Keyword::Double => s.double += 1,
            Keyword::Signed => s.signed += 1,
            Keyword::Unsigned => s.unsigned += 1,
            Keyword::Bool => s.bool += 1,
            Keyword::Complex => s.complex += 1,
            Keyword::Int128 => s.int128 += 1,
            Keyword::Intcap | Keyword::IntcapT => s.intcap += 1,
            Keyword::UintcapT => {
                s.intcap += 1;
                s.unsigned += 1;
            }
            _ => s.auto_type += 1,
        }
        self.advance(system)
    }

    pub fn struct_or_union_specifier(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
    ) -> Result<(), Error> {
        if self.dialect.cpp && self.cpp_class_in_declaration(system, s)? {
            return Ok(());
        }
        let pack = self.pp.pack;
        let union = self.is_keyword(Keyword::Union);
        let kind: &[u8] = if union { b"union." } else { b"struct." };
        self.advance(system)?;
        let a0 = self.mark();
        while self.starts_attribute() || self.is_keyword(Keyword::Alignas) {
            if self.is_keyword(Keyword::Alignas) {
                self.alignment_specifier(system)?;
            } else {
                self.attribute_specifier(system)?;
            }
        }
        let mut tag = [0u8; WORD + 32];
        let named = self.is_name();
        let length = if named {
            let length = self.t.length;
            tag[..length].copy_from_slice(&self.pp.text[..length]);
            self.advance(system)?;
            if self.dialect.cpp && union {
                self.cpp_tag(system, &tag[..length], b"union.")?;
            }
            length
        } else {
            if !self.is(b"{") {
                return Err(self.expected(b"`{` or a tag"));
            }
            self.anonymous += 1;
            let mut d = [0u8; 20];
            let n = cap_common::text::number::decimal(self.anonymous, &mut d);
            let prefix = b"anonymous-";
            tag[..prefix.len()].copy_from_slice(prefix);
            tag[prefix.len()..prefix.len() + n].copy_from_slice(&d[..n]);
            prefix.len() + n
        };
        if self.is(b"{") {
            let h = self.mark();
            self.write(system, if union { b"(union " } else { b"(record " })?;
            self.write(system, kind)?;
            self.write(system, &tag[..length])?;
            self.write(system, b" ")?;
            let head_length = self.mark() - h;
            self.move_to(system, a0, h)?;
            let prev_union = self.in_union;
            self.in_union = union;
            let body_res = self.struct_body(system);
            self.in_union = prev_union;
            let mut fields = body_res?;
            let entries = a0 + head_length;
            if pack > 0 && !self.entries_have(system, entries, fields, b":packed")? {
                let mut entry = [0u8; 32];
                let prefix = b", :packed ";
                entry[..prefix.len()].copy_from_slice(prefix);
                let mut d = [0u8; 20];
                let dn = cap_common::text::number::decimal(pack as u64, &mut d);
                entry[prefix.len()..prefix.len() + dn].copy_from_slice(&d[..dn]);
                let total = prefix.len() + dn;
                self.out.insert(system, fields, &entry[..total])?;
                fields += total as u64;
            }
            let after = self.map(system, entries, fields)?;
            if after > entries {
                self.wrap(system, after, b" ")?;
            }
            self.write(system, b")")?;
            if self.dialect.cpp {
                self.cpp_register_c_record(system, a0, union)?;
            }
            self.hoist(system, a0)?;
            s.anonymous = !named;
            if named && !self.dialect.cpp {
                s.ms_anonymous = true;
            }
        } else {
            self.out.truncate(a0);
            if !self.dialect.cpp {
                s.ms_anonymous = true;
            }
        }
        self.write(system, kind)?;
        let shown = if length > WORD { WORD } else { length };
        self.write(system, &tag[..shown])?;
        s.written = true;
        Ok(())
    }

    pub fn struct_body(&mut self, system: &mut System) -> Result<u64, Error> {
        self.expect(system, b"{")?;
        let f0 = self.mark();
        self.write(system, b"[")?;
        self.struct_declaration_list(system)?;
        let mut first = [0u8; 2];
        self.out.copy(system, f0 + 1, &mut first)?;
        if self.mark() > f0 + 2 && &first == b", " {
            self.out.remove(system, f0 + 1, f0 + 3)?;
        }
        self.write(system, b"]")?;
        self.expect(system, b"}")?;
        let t0 = self.mark();
        while self.starts_attribute() {
            self.attribute_specifier(system)?;
        }
        let moved = self.mark() - t0;
        self.move_to(system, f0, t0)?;
        Ok(f0 + moved)
    }

    pub fn struct_declaration_list(&mut self, system: &mut System) -> Result<(), Error> {
        while !self.is(b"}") && self.t.kind != Kind::End {
            self.struct_declaration(system)?;
        }
        Ok(())
    }

    pub fn struct_declaration(&mut self, system: &mut System) -> Result<(), Error> {
        if self.is(b";") {
            return self.advance(system);
        }
        if self.is_keyword(Keyword::Extension) {
            self.advance(system)?;
            return self.struct_declaration(system);
        }
        if self.is_keyword(Keyword::StaticAssert) {
            let m = self.mark();
            self.static_assert_declaration(system)?;
            return self.hoist(system, m);
        }
        let mut s = Specifiers::new(self.mark());
        self.specifier_qualifier_list(system, &mut s)?;
        if self.is(b";") {
            if s.anonymous || s.ms_anonymous {
                if s.anonymous && !self.dialect.c11 {
                    return Err(Error::at(
                        b"X005",
                        &self.t,
                        &[
                            b"anonymous structures and unions are C11; -std=",
                            self.dialect.name,
                            b" does not have them",
                        ],
                    ));
                }
                self.write(system, b", _ ")?;
                self.out.duplicate(system, s.type_start, s.end)?;
                self.write(system, b" {:anonymous true}")?;
            }
        } else {
            self.struct_declarator_list(system, &s)?;
        }
        self.expect(system, b";")?;
        self.out.remove(system, s.start, s.end)
    }

    pub fn specifier_qualifier_list(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
    ) -> Result<(), Error> {
        self.specifiers(system, s, false)
    }

    pub fn struct_declarator_list(
        &mut self,
        system: &mut System,
        s: &Specifiers,
    ) -> Result<(), Error> {
        self.struct_declarator(system, s)?;
        while self.is(b",") {
            self.advance(system)?;
            self.struct_declarator(system, s)?;
        }
        Ok(())
    }

    pub fn struct_declarator(&mut self, system: &mut System, s: &Specifiers) -> Result<(), Error> {
        self.write(system, b", ")?;
        let c = self.mark();
        self.out.duplicate(system, s.type_start, s.end)?;
        let n = self.mark() - c;
        let mut name = Name::new();
        self.empty_array_at = u64::MAX;
        if !self.is(b":") {
            self.declarator(system, c, n, &mut name)?;
            if !self.in_union && self.empty_array_at == c {
                let mut head = [0u8; 7];
                if self.mark() >= c + 7 {
                    self.out.copy(system, c, &mut head)?;
                    if &head == b"(array " {
                        self.out.remove(system, c, c + 7)?;
                        self.out.insert(system, c, b"(fam ")?;
                    }
                }
            }
            self.empty_array_at = u64::MAX;
        }
        let e0 = self.mark();
        self.out.duplicate(system, s.start, s.type_start)?;
        if self.is(b":") {
            self.advance(system)?;
            self.write(system, b", :bits ")?;
            self.constant_expression(system)?;
        }
        while self.starts_attribute() {
            self.attribute_specifier(system)?;
        }
        let e1 = self.mark();
        if e1 > e0 {
            self.map(system, e0, e1)?;
            self.wrap(system, e0, b" ")?;
        }
        self.wrap(system, c, b" ")?;
        self.wrap(system, c, name.spelling())
    }

    pub fn enum_specifier(&mut self, system: &mut System, s: &mut Specifiers) -> Result<(), Error> {
        self.advance(system)?;
        let scoped =
            self.dialect.cpp && (self.cpp_is(b"class") || self.is_keyword(Keyword::Struct));
        if scoped {
            self.advance(system)?;
        }
        let a0 = self.mark();
        while self.starts_attribute() || self.is_keyword(Keyword::Alignas) {
            if self.is_keyword(Keyword::Alignas) {
                self.alignment_specifier(system)?;
            } else {
                self.attribute_specifier(system)?;
            }
        }
        if scoped {
            self.write(system, b", :cpp/scoped true")?;
        }
        let mut tag = [0u8; WORD];
        let mut row = crate::cpp::state::NONE;
        let mut has_name = false;
        let length = if self.is_name() {
            let length = self.t.length;
            tag[..length].copy_from_slice(&self.pp.text[..length]);
            self.advance(system)?;
            has_name = true;
            length
        } else {
            if !self.is(b"{") && !self.is(b":") {
                return Err(self.expected(b"`{` or a tag"));
            }
            self.anonymous += 1;
            let mut d = [0u8; 20];
            let n = cap_common::text::number::decimal(self.anonymous, &mut d);
            let prefix = b"anonymous-";
            tag[..prefix.len()].copy_from_slice(prefix);
            tag[prefix.len()..prefix.len() + n].copy_from_slice(&d[..n]);
            prefix.len() + n
        };
        let mut underlying = false;
        let mut u0 = 0u64;
        let mut u1 = 0u64;
        if self.is(b":") {
            self.advance(system)?;
            self.write(system, b", :cpp/underlying ")?;
            u0 = self.mark();
            self.type_name(system)?;
            u1 = self.mark();
            underlying = true;
        }
        let defining = self.is(b"{");
        let opaque = !defining && (scoped || underlying) && self.is(b";");
        let mut existing_tag = crate::cpp::state::NONE;
        if self.dialect.cpp && has_name {
            if !defining && !opaque {
                let c = self.cpp_enum_class();
                if c != crate::cpp::state::NONE {
                    let mut i = 0;
                    while i < self.cpp.tag_count {
                        let (t, kind, n) = self.cpp.tags[i];
                        if self.cpp.tag_classes[i] == c
                            && kind == b"enum."
                            && t[..n] == tag[..length]
                        {
                            existing_tag = i;
                        }
                        i += 1;
                    }
                }
                if existing_tag == crate::cpp::state::NONE
                    && let crate::cpp::state::Found::Tag(i) =
                        self.cpp.type_named(&tag[..length], self.scope.depth)
                    && self.cpp.tags[i].1 == b"enum."
                {
                    existing_tag = i;
                }
            }
            if existing_tag == crate::cpp::state::NONE {
                row = self.cpp_tag(system, &tag[..length], b"enum.")?;
                if scoped {
                    self.cpp.tag_scoped[row] = true;
                }
                if underlying {
                    self.cpp_record_enum_underlying(system, row, u0, u1)?;
                }
            }
        }
        if defining || opaque {
            if defining {
                self.advance(system)?;
            }
            let h = self.mark();
            self.write(system, b"(enum ")?;
            self.enum_name(system, &tag[..length])?;
            self.write(system, b" ")?;
            let head_length = self.mark() - h;
            self.move_to(system, a0, h)?;
            let entries = a0 + head_length;
            if defining {
                let v0 = self.mark();
                self.write(system, b"[")?;
                if !self.is(b"}") {
                    let prev_enum = self.cpp.current_enum;
                    if self.dialect.cpp {
                        self.cpp.current_enum = row;
                    }
                    if scoped {
                        self.cpp.scoped_enum = row;
                        self.cpp.scoped_cases = crate::cpp::support::Line::new();
                    }
                    let read = self.enumerator_list(system);
                    if self.dialect.cpp {
                        self.cpp.scoped_enum = crate::cpp::state::NONE;
                        self.cpp.current_enum = prev_enum;
                    }
                    read?;
                    self.out.remove(system, v0 + 1, v0 + 3)?;
                }
                self.write(system, b"]")?;
                self.expect(system, b"}")?;
                let t0 = self.mark();
                while self.starts_attribute() {
                    self.attribute_specifier(system)?;
                }
                let moved = self.mark() - t0;
                self.move_to(system, v0, t0)?;
                let after = self.map(system, entries, v0 + moved)?;
                if after > entries {
                    self.wrap(system, after, b" ")?;
                }
            } else {
                self.map(system, entries, h + head_length)?;
            }
            self.write(system, b")")?;
            self.hoist(system, a0)?;
        } else {
            self.out.truncate(a0);
        }
        if existing_tag != crate::cpp::state::NONE {
            let mut line = crate::cpp::support::Line::new();
            self.cpp_tag_lisp(existing_tag, &mut line);
            self.cpp_write_line(system, &line)?;
        } else {
            self.enum_name(system, &tag[..length])?;
        }
        s.written = true;
        Ok(())
    }

    fn enum_name(&mut self, system: &mut System, tag: &[u8]) -> Result<(), Error> {
        if self.dialect.cpp {
            return self.cpp_enum_name(system, tag);
        }
        self.write(system, b"enum.")?;
        self.write(system, tag)
    }

    pub fn enumerator_list(&mut self, system: &mut System) -> Result<(), Error> {
        if self.dialect.cpp {
            self.cpp.enum_next = 0;
            self.cpp.enum_next_known = true;
        }
        loop {
            self.enumerator(system)?;
            if !self.is(b",") {
                return Ok(());
            }
            self.advance(system)?;
            if self.is(b"}") {
                return Ok(());
            }
        }
    }

    pub fn enumerator(&mut self, system: &mut System) -> Result<(), Error> {
        if !self.is_name() {
            return Err(self.expected(b"an enumerator"));
        }
        self.write(system, b", ")?;
        let (spelled, n) = self.pp.word(&self.t);
        let at = self.t;
        if !(self.dialect.cpp && self.cpp_enumerator(system, &at, &spelled[..n])?) {
            self.write_token(system)?;
        }
        let index = self.t.name;
        self.advance(system)?;
        let e0 = self.mark();
        while self.starts_attribute() {
            self.attribute_specifier(system)?;
        }
        let e1 = self.mark();
        self.write(system, b" ")?;
        let in_class_or_scoped = self.dialect.cpp
            && (self.cpp_enum_class() != crate::cpp::state::NONE
                || self.cpp.scoped_enum != crate::cpp::state::NONE);
        if self.is(b"=") {
            if self.dialect.cpp {
                self.cpp_enumerator_value(system, in_class_or_scoped, &spelled[..n])?;
            }
            self.advance(system)?;
            self.constant_expression(system)?;
        } else {
            self.write(system, b"_")?;
            if self.dialect.cpp {
                self.cpp_enumerator_next(system, in_class_or_scoped, &spelled[..n])?;
            }
        }
        if e1 > e0 {
            let length = e1 - e0;
            let end = self.mark();
            self.out.rotate(system, e0, e1, end)?;
            let at = end - length;
            self.wrap(system, at, b" ")?;
            let end = self.mark();
            self.map(system, at + 1, end)?;
        }
        if self.dialect.cpp
            && (self.cpp_enum_class() != crate::cpp::state::NONE
                || self.cpp.scoped_enum != crate::cpp::state::NONE)
        {
            return Ok(());
        }
        self.declare(system, &spelled[..n], index, false)
    }

    pub fn type_qualifier(&mut self, system: &mut System, s: &mut Specifiers) -> Result<(), Error> {
        match self.t.keyword {
            Keyword::Const => s.constant = true,
            Keyword::Restrict => s.restrict = true,
            Keyword::Volatile => s.volatile = true,
            Keyword::CheriCast => return self.cheri_cast_qualifier(system, s),
            _ => return self.atomic_type_specifier(system, s),
        }
        self.advance(system)
    }

    pub fn cheri_cast_qualifier(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
    ) -> Result<(), Error> {
        if self.text() == b"__sealed_capability" {
            s.sealed_cap = true;
        }
        self.advance(system)
    }

    pub fn atomic_type_specifier(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
    ) -> Result<(), Error> {
        self.advance(system)?;
        if !self.is(b"(") {
            s.atomic = true;
            return Ok(());
        }
        self.advance(system)?;
        self.write(system, b"(atomic ")?;
        self.type_name(system)?;
        self.expect(system, b")")?;
        self.write(system, b")")?;
        s.written = true;
        Ok(())
    }

    pub fn function_specifier(&mut self, system: &mut System) -> Result<(), Error> {
        let entry: &[u8] = if self.is_keyword(Keyword::Inline) {
            b", :inline true"
        } else {
            b", :noreturn true"
        };
        self.write(system, entry)?;
        self.advance(system)
    }

    pub fn alignment_specifier(&mut self, system: &mut System) -> Result<(), Error> {
        self.advance(system)?;
        self.expect(system, b"(")?;
        self.write(system, b", :aligned ")?;
        if self.starts_type() {
            self.write(system, b"(alignof ")?;
            self.type_name(system)?;
            self.write(system, b")")?;
        } else {
            self.constant_expression(system)?;
        }
        self.expect(system, b")")
    }

    pub fn typeof_specifier(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
    ) -> Result<(), Error> {
        self.advance(system)?;
        self.expect(system, b"(")?;
        if self.starts_type() {
            self.type_name(system)?;
        } else {
            let m0 = self.mark();
            self.write(system, b"(typeof ")?;
            let e0 = self.mark();
            self.expression(system)?;
            let e1 = self.mark();
            self.write(system, b")")?;
            if self.dialect.cpp && !self.cpp.dependent {
                let mut expr = crate::cpp::support::Line::new();
                self.cpp_copy(system, e0, e1, &mut expr)?;
                let mut resolved = crate::cpp::support::Line::new();
                if !expr.overflow
                    && self.cpp_text_type(system, expr.get(), false, &mut resolved)?
                    && resolved.length > 0
                    && !resolved.overflow
                {
                    self.out.truncate(m0);
                    self.write(system, resolved.get())?;
                }
            }
        }
        s.written = true;
        self.expect(system, b")")
    }

    pub fn declarator(
        &mut self,
        system: &mut System,
        c: u64,
        n: u64,
        name: &mut Name,
    ) -> Result<u64, Error> {
        if self.dialect.cpp
            && let Some(p) = self.cpp_member_pointer_declarator(system, c, n, name)?
        {
            return Ok(p);
        }
        if self.is(b"*") || (self.dialect.cpp && (self.is(b"&") || self.is(b"&&"))) {
            let pointer = self.is(b"*");
            let (prefix, whole) = if pointer {
                self.pointer(system, c)?
            } else {
                self.reference(system, c)?
            };
            if pointer && self.dialect.cpp && self.is(b"&") {
                return Ok(prefix + self.declarator(system, c, whole, name)?);
            }
            if self.is(b"(") || self.is(b"[") || self.is_name() {
                return Ok(prefix + self.direct_declarator(system, c, whole, name)?);
            }
            return Ok(prefix);
        }
        self.direct_declarator(system, c, n, name)
    }

    pub fn direct_declarator(
        &mut self,
        system: &mut System,
        c: u64,
        n: u64,
        name: &mut Name,
    ) -> Result<u64, Error> {
        let mut moved = 0;
        let mut inner_n = n;
        if self.is_name() {
            let (spelled, length) = self.pp.word(&self.t);
            name.text = spelled;
            name.length = length;
            name.index = self.t.name;
            name.given = true;
            name.token = self.t;
            self.advance(system)?;
            if self.dialect.cpp {
                self.cpp_declarator_name(system, name)?;
            }
        } else if self.is(b"(") {
            self.advance(system)?;
            self.nest()?;
            let prev_shrink = self.cpp.ref_shrink;
            self.cpp.ref_shrink = 0;
            moved = self.parenthesized_declarator(system, c, n, name)?;
            inner_n = n.saturating_sub(self.cpp.ref_shrink);
            self.cpp.ref_shrink = prev_shrink;
            self.depth -= 1;
        } else if self.is(b"[") {
            self.advance(system)?;
            moved = self.array_declarator(system, c, n)?;
        } else {
            return Err(self.expected(b"a declarator"));
        }
        while self.is(b"[") || self.is(b"(") {
            moved += self.declarator_suffix(system, c + moved, inner_n)?;
        }
        Ok(moved)
    }

    pub fn parenthesized_declarator(
        &mut self,
        system: &mut System,
        c: u64,
        n: u64,
        name: &mut Name,
    ) -> Result<u64, Error> {
        if self.dialect.cpp && self.cpp.qualified.found {
            return self.function(system, c, n);
        }
        if self.is(b"*")
            || self.is(b"(")
            || self.is(b"[")
            || self.t.kind == Kind::Identifier
            || (self.dialect.cpp && (self.is(b"&") || self.is(b"&&")))
        {
            let moved = self.declarator(system, c, n, name)?;
            self.expect(system, b")")?;
            return Ok(moved);
        }
        self.function(system, c, n)
    }

    fn function(&mut self, system: &mut System, c: u64, n: u64) -> Result<u64, Error> {
        if self.dialect.cpp && !self.cpp.qualified.found && self.cpp_direct(system)? {
            return Ok(0);
        }
        self.scope.enter(&self.t)?;
        let e0 = self.mark();
        if self.param_depth == 0 {
            self.fn_param_count = 0;
        }
        self.param_depth += 1;
        let param_res = if self.is(b")") && self.dialect.cpp {
            self.write(system, b"(fn [] ")
        } else if self.is(b")") {
            self.write(system, b"(fn {:unprototyped true} [] ")
        } else {
            match self.write(system, b"(fn [") {
                Ok(()) => match self.parameter_type_list(system) {
                    Ok(()) => self.write(system, b"] "),
                    Err(e) => Err(e),
                },
                Err(e) => Err(e),
            }
        };
        self.param_depth -= 1;
        let close_ok = param_res.is_ok() && self.is(b")");
        self.scope.leave(system)?;
        param_res?;
        if !close_ok {
            return Err(self.expected(b"`)`"));
        }
        self.advance(system)?;
        let length = self.mark() - e0;
        self.move_to(system, c, e0)?;
        self.out.insert(system, c + length + n, b")")?;
        Ok(length)
    }

    pub fn declarator_suffix(&mut self, system: &mut System, c: u64, n: u64) -> Result<u64, Error> {
        if self.is(b"[") {
            self.advance(system)?;
            return self.array_declarator(system, c, n);
        }
        self.expect(system, b"(")?;
        let k = self.function(system, c, n)?;
        if self.dialect.cpp && self.cpp_noexcept(system)? {
            self.cpp.saw_noexcept = true;
        }
        if self.dialect.cpp && self.is(b"->") {
            self.advance(system)?;
            let r0 = self.mark();
            self.type_name(system)?;
            self.out.remove(system, c + k, c + k + n)?;
            self.move_to(system, c + k, r0 - n)?;
        }
        if self.dialect.cpp && self.cpp_is(b"requires") {
            self.cpp_trailing_requires(system)?;
        }
        Ok(k)
    }

    pub fn array_declarator(&mut self, system: &mut System, c: u64, n: u64) -> Result<u64, Error> {
        let mut ignored = Specifiers::new(self.mark());
        loop {
            if self.is_keyword(Keyword::Static) {
                self.advance(system)?;
            } else if self.is_keyword(Keyword::Const)
                || self.is_keyword(Keyword::Restrict)
                || self.is_keyword(Keyword::Volatile)
                || self.is_keyword(Keyword::Atomic)
            {
                let m = self.mark();
                self.type_qualifier(system, &mut ignored)?;
                self.out.truncate(m);
            } else {
                break;
            }
        }
        let e0 = self.mark();
        let mut is_vla_star = false;
        let empty_bound = self.is(b"]");
        if !empty_bound {
            self.write(system, b" ")?;
            if !(self.dialect.cpp && self.cpp_array_bound(system)?) {
                self.assignment_expression(system)?;
            }
            if self.mark() == e0 + 2 {
                let mut bound = [0u8; 2];
                self.out.copy(system, e0, &mut bound)?;
                if &bound == b" *" {
                    is_vla_star = true;
                }
            }
        }
        self.write(system, b")")?;
        self.expect(system, b"]")?;
        let end = self.mark();
        self.out.rotate(system, c + n, e0, end)?;
        let mut prefix: u64 = if is_vla_star {
            self.wrap(system, c, b"(vla ")?;
            5
        } else {
            self.wrap(system, c, b"(array ")?;
            7
        };
        if ignored.restrict {
            self.wrap(system, c, b"(restrict ")?;
            self.write(system, b")")?;
            prefix += 10;
        }
        self.empty_array_at = if empty_bound && !ignored.restrict {
            c
        } else {
            u64::MAX
        };
        Ok(prefix)
    }

    pub fn pointer(&mut self, system: &mut System, c: u64) -> Result<(u64, u64), Error> {
        self.expect(system, b"*")?;
        self.wrap(system, c, b"(ptr ")?;
        self.write(system, b")")?;
        let mut prefix = 5;
        let mut q = Specifiers::new(self.mark());
        let e0 = self.mark();
        loop {
            if self.starts_attribute() {
                self.attribute_specifier(system)?;
            } else if self.is_keyword(Keyword::Const)
                || self.is_keyword(Keyword::Restrict)
                || self.is_keyword(Keyword::Volatile)
                || self.is_keyword(Keyword::Atomic)
                || self.is_keyword(Keyword::CheriCast)
            {
                let m = self.mark();
                self.type_qualifier(system, &mut q)?;
                self.out.truncate(m);
            } else {
                break;
            }
        }
        let e1 = self.mark();
        if e1 > e0 {
            let length = e1 - e0;
            self.out.rotate(system, c, e0, e1)?;
            self.map(system, c, c + length)?;
            self.wrap(system, c + length, b" ")?;
            self.wrap(system, c, b"(attributes ")?;
            self.write(system, b")")?;
            prefix += length + 1 + 12;
        }
        let wraps: [(bool, &[u8]); 5] = [
            (q.atomic, b"(atomic "),
            (q.restrict, b"(restrict "),
            (q.sealed_cap, b"(sealed-cap "),
            (q.volatile, b"(volatile "),
            (q.constant, b"(const "),
        ];
        let mut i = 0;
        while i < wraps.len() {
            if wraps[i].0 {
                self.wrap(system, c, wraps[i].1)?;
                self.write(system, b")")?;
                prefix += wraps[i].1.len() as u64;
            }
            i += 1;
        }
        if self.is(b"*") {
            let (more, whole) = self.pointer(system, c)?;
            return Ok((prefix + more, whole));
        }
        Ok((prefix, self.mark() - c))
    }

    pub fn parameter_type_list(&mut self, system: &mut System) -> Result<(), Error> {
        let mut first = true;
        loop {
            if self.is(b"...") {
                self.write(system, b"...")?;
                return self.advance(system);
            }
            let p0 = self.mark();
            self.parameter_declaration(system)?;
            if first && self.is(b")") && self.mark() - p0 == 6 {
                let mut text = [0u8; 6];
                self.out.copy(system, p0, &mut text)?;
                if &text == b"_ void" {
                    self.out.truncate(p0);
                }
            }
            first = false;
            if !self.is(b",") {
                return Ok(());
            }
            self.advance(system)?;
            self.write(system, b", ")?;
        }
    }

    pub fn parameter_declaration(&mut self, system: &mut System) -> Result<(), Error> {
        let mut s = Specifiers::new(self.mark());
        let prev_in_param = self.cpp.in_param_spec;
        self.cpp.in_param_spec = true;
        let ds = self.declaration_specifiers(system, &mut s);
        self.cpp.in_param_spec = prev_in_param;
        ds?;
        let c = self.mark();
        self.out.duplicate(system, s.type_start, s.end)?;
        let n = self.mark() - c;
        let mut name = Name::new();
        if self.starts_declarator() {
            self.declarator(system, c, n, &mut name)?;
        }
        if self.dialect.cpp && self.cpp.in_pattern && self.is(b"...") && !name.given {
            self.advance(system)?;
            self.write(system, b")")?;
            self.wrap(system, c, b"(pack ")?;
            self.out.remove(system, s.start, s.end)?;
            return Ok(());
        }
        if self.dialect.cpp && self.cpp_pack_parameter(system)? {
            self.write(system, b")")?;
            self.wrap(system, c, b"(expand ")?;
        }
        let e0 = self.mark();
        self.out.duplicate(system, s.start, s.type_start)?;
        while self.starts_attribute() {
            self.attribute_specifier(system)?;
        }
        if self.dialect.cpp && self.cpp.forward_parameter {
            self.cpp.forward_parameter = false;
            self.write(system, b", :cpp/auto :forward")?;
        }
        if self.dialect.cpp && self.is(b"=") {
            self.advance(system)?;
            self.write(system, b", :cpp/default ")?;
            let d0 = self.mark();
            self.cpp_full_open()?;
            self.assignment_expression(system)?;
            if !self.cpp.dependent && !self.cpp.generic {
                let mut pty = crate::cpp::support::Line::new();
                self.cpp_copy(system, c, e0, &mut pty)?;
                let pcls = self.cpp.class_unqualified(pty.get());
                let pcls = if pcls != crate::cpp::state::NONE {
                    pcls
                } else {
                    self.class_through(pty.get())
                };
                if pcls != crate::cpp::state::NONE {
                    let _ = self.cpp_implicit_construct(system, pcls, d0)?;
                }
            }
            self.cpp_full_close(system, false)?;
        }
        let e1 = self.mark();
        if e1 > e0 {
            self.map(system, e0, e1)?;
            self.wrap(system, e0, b" ")?;
        }
        self.wrap(system, c, b" ")?;
        self.wrap(system, c, name.spelling())?;
        if name.given {
            self.declare(system, name.spelling(), name.index, false)?;
            if self.param_depth == 1 && name.index != NO_NAME && self.fn_param_count < 64 {
                self.fn_params[self.fn_param_count] = name.index;
                self.fn_param_count += 1;
            }
        }
        self.out.remove(system, s.start, s.end)
    }

    pub fn type_name(&mut self, system: &mut System) -> Result<(), Error> {
        let mut s = Specifiers::new(self.mark());
        self.specifier_qualifier_list(system, &mut s)?;
        if self.is(b"*")
            || self.is(b"(")
            || self.is(b"[")
            || (self.dialect.cpp && (self.is(b"&") || self.is(b"&&")))
        {
            let mut name = Name::new();
            self.declarator(system, s.type_start, s.end - s.type_start, &mut name)?;
            if name.given {
                return Err(Error::at(
                    b"X006",
                    &name.token,
                    &[
                        b"a type name declares nothing, but `",
                        name.spelling(),
                        b"` is named",
                    ],
                ));
            }
        }
        self.out.remove(system, s.start, s.type_start)
    }

    pub fn initializer(&mut self, system: &mut System) -> Result<(), Error> {
        if self.is(b"{") {
            self.advance(system)?;
            self.nest()?;
            self.write(system, b"[")?;
            if !self.is(b"}") {
                self.initializer_list(system)?;
            }
            self.write(system, b"]")?;
            self.depth -= 1;
            return self.expect(system, b"}");
        }
        self.assignment_expression(system)
    }

    pub fn initializer_list(&mut self, system: &mut System) -> Result<(), Error> {
        let mut first = true;
        loop {
            if !first {
                self.write(system, b" ")?;
            }
            first = false;
            let designated = self.is(b"[") || self.is(b".");
            if designated {
                self.designation(system)?;
            }
            self.initializer(system)?;
            if designated {
                self.write(system, b")")?;
            }
            if !self.is(b",") {
                return Ok(());
            }
            self.advance(system)?;
            if self.is(b"}") {
                return Ok(());
            }
        }
    }

    pub fn designation(&mut self, system: &mut System) -> Result<(), Error> {
        self.write(system, b"(designate [")?;
        self.designator(system)?;
        while self.is(b"[") || self.is(b".") {
            self.write(system, b" ")?;
            self.designator(system)?;
        }
        self.expect(system, b"=")?;
        self.write(system, b"] ")
    }

    pub fn designator(&mut self, system: &mut System) -> Result<(), Error> {
        if self.is(b".") {
            self.advance(system)?;
            if !self.is_name() {
                return Err(self.expected(b"a member name"));
            }
            self.write(system, b":")?;
            self.write_token(system)?;
            return self.advance(system);
        }
        self.expect(system, b"[")?;
        self.write(system, b"(at ")?;
        self.constant_expression(system)?;
        if self.is(b"...") {
            self.advance(system)?;
            self.write(system, b" ")?;
            self.constant_expression(system)?;
        }
        self.expect(system, b"]")?;
        self.write(system, b")")
    }

    pub fn static_assert_declaration(&mut self, system: &mut System) -> Result<(), Error> {
        self.advance(system)?;
        self.expect(system, b"(")?;
        self.write(system, b"(static-assert ")?;
        self.constant_expression(system)?;
        if self.is(b",") {
            self.advance(system)?;
            if self.t.kind != Kind::StringLiteral {
                return Err(self.expected(b"a string literal"));
            }
            self.write(system, b" ")?;
            self.strings(system)?;
        }
        self.expect(system, b")")?;
        self.write(system, b")")?;
        self.expect(system, b";")
    }

    pub fn attribute_specifier(&mut self, system: &mut System) -> Result<(), Error> {
        let gnu = self.is_keyword(Keyword::Attribute);
        self.advance(system)?;
        if gnu {
            self.expect(system, b"(")?;
            self.expect(system, b"(")?;
        }
        let close: &[u8] = if gnu { b")" } else { b"]" };
        if !self.is(close) && !self.is(b",") {
            self.attribute(system)?;
        }
        while self.is(b",") {
            self.advance(system)?;
            if !self.is(close) && !self.is(b",") {
                self.attribute(system)?;
            }
        }
        self.expect(system, close)?;
        self.expect(system, close)
    }

    pub fn attribute(&mut self, system: &mut System) -> Result<(), Error> {
        if !(self.is_name() || self.t.kind == Kind::Keyword) {
            return Err(self.expected(b"an attribute name"));
        }
        self.write(system, b", :")?;
        self.attribute_word(system)?;
        self.advance(system)?;
        if self.is(b":") {
            self.advance(system)?;
            self.expect(system, b":")?;
            if !(self.is_name() || self.t.kind == Kind::Keyword) {
                return Err(self.expected(b"an attribute name"));
            }
            self.write(system, b"/")?;
            self.attribute_word(system)?;
            self.advance(system)?;
        }
        if !self.is(b"(") {
            return self.write(system, b" true");
        }
        self.advance(system)?;
        self.write(system, b" ")?;
        let v0 = self.mark();
        self.write(system, b"[")?;
        let mut count = 0;
        if !self.is(b")") {
            self.argument_expression_list(system)?;
            count = 2;
            let mut one = [0u8; 1];
            let end = self.mark();
            let mut depth = 0i32;
            let mut at = v0 + 1;
            let mut separators = 0;
            let mut quoted = false;
            while at < end {
                self.out.copy(system, at, &mut one)?;
                match one[0] {
                    b'"' => quoted = !quoted,
                    b'\\' if quoted => at += 1,
                    b'(' | b'[' | b'{' if !quoted => depth += 1,
                    b')' | b']' | b'}' if !quoted => depth -= 1,
                    b' ' if !quoted && depth == 0 => separators += 1,
                    _ => {}
                }
                at += 1;
            }
            if separators == 0 {
                count = 1;
            }
        }
        self.expect(system, b")")?;
        if count == 1 {
            self.out.remove(system, v0, v0 + 1)?;
            return Ok(());
        }
        self.write(system, b"]")
    }

    fn attribute_word(&mut self, system: &mut System) -> Result<(), Error> {
        let (w, n) = self.pp.word(&self.t);
        let mut word = &w[..n];
        if n > 4 && &word[..2] == b"__" && &word[n - 2..] == b"__" {
            word = &word[2..n - 2];
        }
        self.write(system, word)
    }

    fn entries_have(
        &mut self,
        system: &mut System,
        from: u64,
        to: u64,
        key: &[u8],
    ) -> Result<bool, Error> {
        if to <= from || key.is_empty() || (to - from) < key.len() as u64 {
            return Ok(false);
        }
        let len = (to - from) as usize;
        if len > 1024 {
            return Ok(false);
        }
        let mut buf = [0u8; 1024];
        self.out.copy(system, from, &mut buf[..len])?;
        let mut i = 0;
        while i + key.len() <= len {
            if &buf[i..i + key.len()] == key {
                return Ok(true);
            }
            i += 1;
        }
        Ok(false)
    }
}
