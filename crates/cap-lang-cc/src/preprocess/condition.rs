// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::kind::Kind;
use crate::lex::literal::Literal;
use crate::lex::token::{Token, WORD};

use super::includes::PATH;
use super::predefined::{ATTRIBUTES, BUILTINS, next_row};
use super::preprocessor::Preprocessor;

pub const HAS: &[u8] = include_bytes!("../../../../tables/cpp/has.lisp");

const CPP_OPERATORS: [(&[u8], &[u8]); 7] = [
    (b"__has_feature", b"feature"),
    (b"__has_extension", b"extension"),
    (b"__has_cpp_attribute", b"cpp-attribute"),
    (b"__has_declspec_attribute", b"declspec-attribute"),
    (b"__is_identifier", b"identifier"),
    (b"__has_attribute", b"attribute"),
    (b"__has_builtin", b"builtin"),
];

const OPERATORS: [&[u8]; 6] = [
    b"defined",
    b"__has_attribute",
    b"__has_c_attribute",
    b"__has_builtin",
    b"__has_include",
    b"__has_include_next",
];

type Value = (u64, bool);

pub struct Condition {
    current: Token,
    text: [u8; WORD],
    length: usize,
}

impl Condition {
    pub fn has_operator(
        &mut self,
        pp: &mut Preprocessor,
        system: &mut System,
    ) -> Result<Value, Error> {
        let mut which = [0u8; 32];
        let w = self.length;
        which[..w].copy_from_slice(&self.text[..w]);
        let at = self.current;
        self.advance_raw(pp, system)?;
        self.expect(pp, system, b"(", true)?;
        let value = if &which[..w] == b"__has_include" || &which[..w] == b"__has_include_next" {
            let mut header = [0u8; PATH];
            let mut n = 0;
            let quoted = self.current.kind == Kind::StringLiteral;
            if quoted {
                let l = pp.text[..self.current.length].len();
                if l >= 2 && l - 2 < PATH {
                    header[..l - 2].copy_from_slice(&pp.text[1..l - 1]);
                    n = l - 2;
                }
                self.advance_raw(pp, system)?;
            } else if self.is(b"<") {
                self.advance_raw(pp, system)?;
                while !self.is(b">") {
                    if self.current.kind == Kind::Line || self.current.kind == Kind::End {
                        return Err(Error::at(b"X007", &at, &[b"missing '>' in __has_include"]));
                    }
                    if n > 0 && self.current.space && n < PATH {
                        header[n] = b' ';
                        n += 1;
                    }
                    if n + self.length < PATH {
                        header[n..n + self.length].copy_from_slice(&self.text[..self.length]);
                        n += self.length;
                    }
                    self.advance_raw(pp, system)?;
                }
                self.advance_raw(pp, system)?;
            } else {
                return Err(Error::at(
                    b"X007",
                    &at,
                    &[b"__has_include expects \"FILENAME\" or <FILENAME>"],
                ));
            }
            let next = &which[..w] == b"__has_include_next";
            let level = pp.includes.depth - 1;
            let from = if next && pp.includes.found[level] != super::includes::NOT_FOUND {
                pp.includes.found[level] + 1
            } else {
                0
            };
            let mut path = [0u8; PATH];
            let found = pp.includes.find(
                system,
                &mut pp.names,
                &header[..n],
                quoted && !next,
                from,
                &mut path,
            )?;
            found.is_some() as u64
        } else if let Some(kind) = if pp.dialect.cpp {
            has_kind(&which[..w])
        } else {
            c_has_kind(&which[..w])
        } {
            self.cpp_has(pp, system, &at, &which[..w], kind)?
        } else {
            if self.current.kind != Kind::Identifier && self.current.kind != Kind::Keyword {
                return Err(Error::at(
                    b"X007",
                    &at,
                    &[&which[..w], b" requires an identifier"],
                ));
            }
            let mut name = [0u8; WORD];
            let mut n = self.length;
            name[..n].copy_from_slice(&self.text[..n]);
            self.advance_raw(pp, system)?;
            if self.is(b":") {
                self.advance_raw(pp, system)?;
                self.expect(pp, system, b":", true)?;
                let scope_gnu = &name[..n] == b"gnu" || &name[..n] == b"__gnu__";
                let scope_cheriot = &name[..n] == b"cheriot";
                let inner = self.length;
                if scope_cheriot && 8 + inner <= name.len() {
                    name[..8].copy_from_slice(b"cheriot/");
                    name[8..8 + inner].copy_from_slice(&self.text[..inner]);
                    n = 8 + inner;
                } else {
                    n = inner;
                    name[..n].copy_from_slice(&self.text[..n]);
                }
                self.advance_raw(pp, system)?;
                if !scope_gnu && !scope_cheriot {
                    n = 0;
                }
            }
            let mut bare = &name[..n];
            if n > 4 && &name[..2] == b"__" && &name[n - 2..n] == b"__" {
                bare = &name[2..n - 2];
            }
            let table: &[&[u8]] = if &which[..w] == b"__has_builtin" {
                &BUILTINS
            } else {
                &ATTRIBUTES
            };
            let mut found = false;
            let mut i = 0;
            while i < table.len() {
                if table[i] == bare {
                    found = true;
                }
                i += 1;
            }
            if &which[..w] != b"__has_builtin"
                && !bare.is_empty()
                && crate::typing::cheriot::known(bare)
            {
                found = true;
            }
            if &which[..w] == b"__has_builtin"
                && crate::typing::builtins::capability(bare).is_some()
            {
                found = true;
            }
            if &which[..w] == b"__has_builtin" && crate::typing::atomics::atomic(bare).is_some() {
                found = true;
            }
            if &which[..w] == b"__has_builtin"
                && pp.dialect.cpp
                && crate::cpp::evaluate::is_trait(&name[..n])
            {
                found = true;
            }
            found as u64
        };
        if !self.is(b")") {
            return Err(Error::at(
                b"X007",
                &self.current,
                &[b"missing ')' after ", &which[..w]],
            ));
        }
        self.advance(pp, system)?;
        Ok((value, false))
    }

    pub fn if_additive(
        &mut self,
        pp: &mut Preprocessor,
        system: &mut System,
        evaluate: bool,
    ) -> Result<Value, Error> {
        let mut a = self.if_multiplicative(pp, system, evaluate)?;
        while self.is(b"+") || self.is(b"-") {
            let plus = self.is(b"+");
            self.advance(pp, system)?;
            let b = self.if_multiplicative(pp, system, evaluate)?;
            let v = if plus {
                a.0.wrapping_add(b.0)
            } else {
                a.0.wrapping_sub(b.0)
            };
            a = (v, a.1 || b.1);
        }
        Ok(a)
    }

    pub fn if_and(
        &mut self,
        pp: &mut Preprocessor,
        system: &mut System,
        evaluate: bool,
    ) -> Result<Value, Error> {
        let mut a = self.if_equality(pp, system, evaluate)?;
        while self.is(b"&") {
            self.advance(pp, system)?;
            let b = self.if_equality(pp, system, evaluate)?;
            a = (a.0 & b.0, a.1 || b.1);
        }
        Ok(a)
    }

    pub fn if_equality(
        &mut self,
        pp: &mut Preprocessor,
        system: &mut System,
        evaluate: bool,
    ) -> Result<Value, Error> {
        let mut a = self.if_relational(pp, system, evaluate)?;
        while self.is(b"==") || self.is(b"!=") {
            let equal = self.is(b"==");
            self.advance(pp, system)?;
            let b = self.if_relational(pp, system, evaluate)?;
            a = (((a.0 == b.0) == equal) as u64, false);
        }
        Ok(a)
    }

    pub fn if_exclusive_or(
        &mut self,
        pp: &mut Preprocessor,
        system: &mut System,
        evaluate: bool,
    ) -> Result<Value, Error> {
        let mut a = self.if_and(pp, system, evaluate)?;
        while self.is(b"^") {
            self.advance(pp, system)?;
            let b = self.if_and(pp, system, evaluate)?;
            a = (a.0 ^ b.0, a.1 || b.1);
        }
        Ok(a)
    }

    pub fn if_expression(
        &mut self,
        pp: &mut Preprocessor,
        system: &mut System,
        evaluate: bool,
    ) -> Result<Value, Error> {
        let c = self.if_logical_or(pp, system, evaluate)?;
        if !self.is(b"?") {
            return Ok(c);
        }
        self.advance(pp, system)?;
        let a = self.if_expression(pp, system, evaluate && c.0 != 0)?;
        self.expect(pp, system, b":", false)?;
        let b = self.if_expression(pp, system, evaluate && c.0 == 0)?;
        let unsigned = a.1 || b.1;
        Ok((if c.0 != 0 { a.0 } else { b.0 }, unsigned))
    }

    pub fn if_inclusive_or(
        &mut self,
        pp: &mut Preprocessor,
        system: &mut System,
        evaluate: bool,
    ) -> Result<Value, Error> {
        let mut a = self.if_exclusive_or(pp, system, evaluate)?;
        while self.is(b"|") {
            self.advance(pp, system)?;
            let b = self.if_exclusive_or(pp, system, evaluate)?;
            a = (a.0 | b.0, a.1 || b.1);
        }
        Ok(a)
    }

    pub fn if_logical_and(
        &mut self,
        pp: &mut Preprocessor,
        system: &mut System,
        evaluate: bool,
    ) -> Result<Value, Error> {
        let mut a = self.if_inclusive_or(pp, system, evaluate)?;
        while self.is(b"&&") {
            self.advance(pp, system)?;
            let b = self.if_inclusive_or(pp, system, evaluate && a.0 != 0)?;
            a = ((a.0 != 0 && b.0 != 0) as u64, false);
        }
        Ok(a)
    }

    pub fn if_logical_or(
        &mut self,
        pp: &mut Preprocessor,
        system: &mut System,
        evaluate: bool,
    ) -> Result<Value, Error> {
        let mut a = self.if_logical_and(pp, system, evaluate)?;
        while self.is(b"||") {
            self.advance(pp, system)?;
            let b = self.if_logical_and(pp, system, evaluate && a.0 == 0)?;
            a = ((a.0 != 0 || b.0 != 0) as u64, false);
        }
        Ok(a)
    }

    pub fn if_multiplicative(
        &mut self,
        pp: &mut Preprocessor,
        system: &mut System,
        evaluate: bool,
    ) -> Result<Value, Error> {
        let mut a = self.if_unary(pp, system, evaluate)?;
        while self.is(b"*") || self.is(b"/") || self.is(b"%") {
            let op = self.text[0];
            let at = self.current;
            self.advance(pp, system)?;
            let b = self.if_unary(pp, system, evaluate)?;
            let unsigned = a.1 || b.1;
            let v = if op == b'*' {
                a.0.wrapping_mul(b.0)
            } else if b.0 == 0 {
                if evaluate {
                    return Err(Error::at(b"X007", &at, &[b"division by zero in #if"]));
                }
                0
            } else if unsigned {
                if op == b'/' { a.0 / b.0 } else { a.0 % b.0 }
            } else if op == b'/' {
                (a.0 as i64).wrapping_div(b.0 as i64) as u64
            } else {
                (a.0 as i64).wrapping_rem(b.0 as i64) as u64
            };
            a = (v, unsigned);
        }
        Ok(a)
    }

    pub fn if_primary(
        &mut self,
        pp: &mut Preprocessor,
        system: &mut System,
        evaluate: bool,
    ) -> Result<Value, Error> {
        let t = self.current;
        match t.kind {
            Kind::Number => {
                let text = &self.text[..self.length];
                if Literal::is_floating(text) {
                    return Err(Error::at(
                        b"X007",
                        &t,
                        &[b"floating constant in preprocessor expression"],
                    ));
                }
                let v = match Literal::integer(text) {
                    Some(i) if !i.overflow => i,
                    _ => {
                        return Err(Error::at(
                            b"X007",
                            &t,
                            &[b"invalid integer constant in #if: `", text, b"`"],
                        ));
                    }
                };
                let unsigned = v.unsigned || v.value > i64::MAX as u64;
                self.advance(pp, system)?;
                Ok((v.value, unsigned))
            }
            Kind::Character => {
                let v = match Literal::character(&self.text[..self.length], pp.signed_char) {
                    Some(v) => v,
                    None => {
                        return Err(Error::at(
                            b"X007",
                            &t,
                            &[b"invalid character constant in #if"],
                        ));
                    }
                };
                self.advance(pp, system)?;
                Ok((v as u64, false))
            }
            Kind::Identifier => {
                if self.is(b"defined") {
                    self.advance_raw(pp, system)?;
                    let paren = self.is(b"(");
                    if paren {
                        self.advance_raw(pp, system)?;
                    }
                    if self.current.kind != Kind::Identifier {
                        return Err(Error::at(
                            b"X007",
                            &self.current,
                            &[b"operator \"defined\" requires an identifier"],
                        ));
                    }
                    let mut name = [0u8; WORD];
                    let n = self.length;
                    name[..n].copy_from_slice(&self.text[..n]);
                    let v = pp.defined(system, &name[..n])?;
                    if paren {
                        self.advance_raw(pp, system)?;
                        if !self.is(b")") {
                            return Err(Error::at(
                                b"X007",
                                &self.current,
                                &[b"missing ')' after \"defined\""],
                            ));
                        }
                    }
                    self.advance(pp, system)?;
                    return Ok((v as u64, false));
                }
                if Condition::operator(&self.text[..self.length], pp.dialect.cpp) {
                    return self.has_operator(pp, system);
                }
                let is_true = pp.dialect.cpp && self.is(b"true");
                self.advance(pp, system)?;
                Ok((if is_true { 1 } else { 0 }, false))
            }
            _ => {
                if self.is(b"(") {
                    self.advance(pp, system)?;
                    let v = self.if_expression(pp, system, evaluate)?;
                    self.expect(pp, system, b")", false)?;
                    return Ok(v);
                }
                Err(Error::at(
                    b"X007",
                    &t,
                    &[
                        b"token `",
                        &self.text[..self.length],
                        b"` is not valid in preprocessor expressions",
                    ],
                ))
            }
        }
    }

    pub fn if_relational(
        &mut self,
        pp: &mut Preprocessor,
        system: &mut System,
        evaluate: bool,
    ) -> Result<Value, Error> {
        let mut a = self.if_shift(pp, system, evaluate)?;
        while self.is(b"<") || self.is(b">") || self.is(b"<=") || self.is(b">=") {
            let mut op = [0u8; 2];
            let n = self.length;
            op[..n].copy_from_slice(&self.text[..n]);
            self.advance(pp, system)?;
            let b = self.if_shift(pp, system, evaluate)?;
            a = (compare(a, b, &op[..n]) as u64, false);
        }
        Ok(a)
    }

    pub fn if_shift(
        &mut self,
        pp: &mut Preprocessor,
        system: &mut System,
        evaluate: bool,
    ) -> Result<Value, Error> {
        let mut a = self.if_additive(pp, system, evaluate)?;
        while self.is(b"<<") || self.is(b">>") {
            let left = self.is(b"<<");
            self.advance(pp, system)?;
            let b = self.if_additive(pp, system, evaluate)?;
            let count = if b.0 >= 64 { 64 } else { b.0 as u32 };
            let v = if count >= 64 {
                if !left && !a.1 && (a.0 as i64) < 0 {
                    u64::MAX
                } else {
                    0
                }
            } else if left {
                a.0 << count
            } else if a.1 {
                a.0 >> count
            } else {
                ((a.0 as i64) >> count) as u64
            };
            a = (v, a.1);
        }
        Ok(a)
    }

    pub fn if_unary(
        &mut self,
        pp: &mut Preprocessor,
        system: &mut System,
        evaluate: bool,
    ) -> Result<Value, Error> {
        if self.is(b"+") || self.is(b"-") || self.is(b"~") || self.is(b"!") {
            let op = self.text[0];
            self.advance(pp, system)?;
            let a = self.if_unary(pp, system, evaluate)?;
            return Ok(match op {
                b'+' => a,
                b'-' => (a.0.wrapping_neg(), a.1),
                b'~' => (!a.0, a.1),
                _ => ((a.0 == 0) as u64, false),
            });
        }
        self.if_primary(pp, system, evaluate)
    }

    pub fn operator(name: &[u8], cpp: bool) -> bool {
        if cpp && has_kind(name).is_some() {
            return true;
        }
        if c_has_kind(name).is_some() {
            return true;
        }
        let mut i = 0;
        while i < OPERATORS.len() {
            if OPERATORS[i] == name {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn run(pp: &mut Preprocessor, system: &mut System, at: &Token) -> Result<bool, Error> {
        pp.in_if = true;
        let mut c = Condition {
            current: Token::new(Kind::Line),
            text: [0; WORD],
            length: 0,
        };
        let result = c.whole(pp, system, at);
        pp.in_if = false;
        result
    }

    fn advance(&mut self, pp: &mut Preprocessor, system: &mut System) -> Result<(), Error> {
        self.current = pp.next(system)?;
        self.keep(pp);
        Ok(())
    }

    fn advance_raw(&mut self, pp: &mut Preprocessor, system: &mut System) -> Result<(), Error> {
        self.current = pp.read(system)?;
        self.keep(pp);
        Ok(())
    }

    fn cpp_has(
        &mut self,
        pp: &mut Preprocessor,
        system: &mut System,
        at: &Token,
        which: &[u8],
        kind: &'static [u8],
    ) -> Result<u64, Error> {
        let bare = kind != b"builtin" && kind != b"identifier";
        let mut name = [0u8; 2 * WORD + 2];
        let mut n = 0;
        let mut part = 0;
        loop {
            if self.current.kind != Kind::Identifier && self.current.kind != Kind::Keyword {
                return Err(Error::at(b"X007", at, &[which, b" requires an identifier"]));
            }
            let mut word = &self.text[..self.length];
            if bare && word.len() > 4 && word.starts_with(b"__") && word.ends_with(b"__") {
                word = &word[2..word.len() - 2];
            }
            if part == 0 && word == b"_Clang" {
                word = b"clang";
            }
            name[n..n + word.len()].copy_from_slice(word);
            n += word.len();
            self.advance_raw(pp, system)?;
            if part == 1 || !self.is(b":") {
                break;
            }
            self.advance_raw(pp, system)?;
            self.expect(pp, system, b":", true)?;
            name[n..n + 2].copy_from_slice(b"::");
            n += 2;
            part = 1;
        }
        if !pp.dialect.cpp && name[..n].starts_with(b"cxx_") {
            return Ok(0);
        }
        if kind == b"builtin" && &name[..n] == b"__builtin_cheriot_sealing_type" {
            return Ok(0);
        }
        Ok(has_answer(pp, kind, &name[..n]))
    }

    fn expect(
        &mut self,
        pp: &mut Preprocessor,
        system: &mut System,
        spelling: &[u8],
        raw: bool,
    ) -> Result<(), Error> {
        if !self.is(spelling) {
            return Err(Error::at(
                b"X007",
                &self.current,
                &[b"expected `", spelling, b"` in preprocessor expression"],
            ));
        }
        if raw {
            self.advance_raw(pp, system)
        } else {
            self.advance(pp, system)
        }
    }

    fn is(&self, spelling: &[u8]) -> bool {
        (self.current.kind == Kind::Punctuator || self.current.kind == Kind::Identifier)
            && &self.text[..self.length] == spelling
    }

    fn keep(&mut self, pp: &Preprocessor) {
        let n = if self.current.length < WORD {
            self.current.length
        } else {
            WORD
        };
        self.text[..n].copy_from_slice(&pp.text[..n]);
        self.length = n;
    }

    fn whole(
        &mut self,
        pp: &mut Preprocessor,
        system: &mut System,
        at: &Token,
    ) -> Result<bool, Error> {
        self.advance(pp, system)?;
        if self.current.kind == Kind::Line {
            return Err(Error::at(b"X007", at, &[b"#if with no expression"]));
        }
        let v = self.if_expression(pp, system, true)?;
        if self.current.kind != Kind::Line {
            return Err(Error::at(
                b"X007",
                &self.current,
                &[
                    b"missing binary operator before `",
                    &self.text[..self.length],
                    b"`",
                ],
            ));
        }
        Ok(v.0 != 0)
    }
}

fn c_has_kind(which: &[u8]) -> Option<&'static [u8]> {
    match which {
        b"__has_feature" => Some(b"feature"),
        b"__has_extension" => Some(b"extension"),
        _ => None,
    }
}

fn compare(a: Value, b: Value, op: &[u8]) -> bool {
    let unsigned = a.1 || b.1;
    match op {
        b"<" => {
            if unsigned {
                a.0 < b.0
            } else {
                (a.0 as i64) < (b.0 as i64)
            }
        }
        b">" => {
            if unsigned {
                a.0 > b.0
            } else {
                (a.0 as i64) > (b.0 as i64)
            }
        }
        b"<=" => {
            if unsigned {
                a.0 <= b.0
            } else {
                (a.0 as i64) <= (b.0 as i64)
            }
        }
        _ => {
            if unsigned {
                a.0 >= b.0
            } else {
                (a.0 as i64) >= (b.0 as i64)
            }
        }
    }
}

fn has_answer(pp: &Preprocessor, kind: &[u8], name: &[u8]) -> u64 {
    if (kind == b"feature" || kind == b"extension")
        && (name == b"capabilities" || name == b"cheri")
        && let Some(c) = &pp.has_conditions
    {
        return c.capabilities as u64;
    }
    let mut at = 0;
    while let Some(row) = next_row(HAS, at) {
        at = row.next;
        if row.head != kind || row.name != name {
            continue;
        }
        let holds = match &pp.has_conditions {
            Some(c) => c.hold(row.conditions),
            None => true,
        };
        if !holds {
            continue;
        }
        let mut value = 0u64;
        let mut i = 0;
        while i < row.rest.len() {
            let c = row.rest[i];
            if c.is_ascii_digit() {
                value = value * 10 + (c - b'0') as u64;
            }
            i += 1;
        }
        return value;
    }
    (kind == b"identifier") as u64
}

fn has_kind(which: &[u8]) -> Option<&'static [u8]> {
    let mut i = 0;
    while i < CPP_OPERATORS.len() {
        if CPP_OPERATORS[i].0 == which {
            return Some(CPP_OPERATORS[i].1);
        }
        i += 1;
    }
    None
}
