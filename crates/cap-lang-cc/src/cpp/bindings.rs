// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::state::{NONE, Role};
use crate::error::Error;
use crate::parse::declarations::Specifiers;
use crate::parse::parser::Parser;
use cap_common::system::system::System;

pub(crate) const BIND: &[u8] = b"__cap_bind_";
const NAMES: usize = 8;

impl Parser {
    pub(crate) fn cpp_structured_binding(
        &mut self,
        system: &mut System,
        s: &Specifiers,
    ) -> Result<bool, Error> {
        if self.cpp.structuring || !(self.is(b"[") || self.is(b"&") || self.is(b"&&")) {
            return Ok(false);
        }
        let at = self.t;
        let start = self.cpp_record(system)?;
        let reference: &[u8] = if self.is(b"&") {
            b"&"
        } else if self.is(b"&&") {
            b"&&"
        } else {
            b""
        };
        if !reference.is_empty() {
            self.advance(system)?;
        }
        if !self.is(b"[") {
            let r = self.cpp_range(start);
            self.cpp_replay(system, r.start, r.end, NONE)?;
            return Ok(false);
        }
        self.advance(system)?;
        let mut names = [[0u8; 64]; NAMES];
        let mut lengths = [0usize; NAMES];
        let mut count = 0;
        loop {
            if !self.is_name() || self.text().len() > 64 {
                self.cpp_stop();
                return Err(self.expected(b"a name in a structured binding"));
            }
            if count == NAMES {
                self.cpp_stop();
                return Err(Error::at(
                    b"R010",
                    &self.t,
                    &[b"more than 8 names in one structured binding"],
                ));
            }
            let n = self.text().len();
            names[count][..n].copy_from_slice(self.text());
            lengths[count] = n;
            count += 1;
            self.advance(system)?;
            if self.is(b"]") {
                break;
            }
            if !self.is(b",") {
                self.cpp_stop();
                return Err(self.expected(b"`,` or `]`"));
            }
            self.advance(system)?;
        }
        self.advance(system)?;
        self.cpp_stop();
        if !self.is(b"=") {
            return Err(Error::at(
                b"X005",
                &self.t,
                &[b"a structured binding initialized other than by `=` is not in the covered C++ subset (specification section 11.4)"],
            ));
        }
        let mut number = [0u8; 20];
        self.cpp.structured += 1;
        let digits = cap_common::text::number::decimal(self.cpp.structured, &mut number);
        let n = &number[..digits];
        let made = self.cpp.tokens()?.length();
        if !reference.is_empty() {
            self.cpp_save_punctuator(system, &at, reference)?;
        }
        self.cpp_save_word(system, &at, BIND, n)?;
        let end = self.cpp.tokens()?.length();
        self.cpp_replay(system, made, end, NONE)?;
        self.cpp.structuring = true;
        self.cpp.local_mark = b", :cpp/binding true";
        let r = self.init_declarator(system, s);
        self.cpp.structuring = false;
        r?;
        let v = self.cpp.variable_count;
        let class = if v > 0 {
            self.cpp.variables[v - 1].class
        } else {
            NONE
        };
        let mut fields = [0usize; NAMES];
        let mut use_std_get = false;
        if class != NONE {
            let mut k = 0;
            let mut i = 0;
            while i < self.cpp.member_count {
                let m = self.cpp.member_at(i);
                if m.class == class && m.role == Role::Field && m.instance == NONE {
                    if k == count {
                        k += 1;
                        break;
                    }
                    fields[k] = i;
                    k += 1;
                }
                i += 1;
            }
            if k != count {
                let cl = self.cpp.class_at(class);
                let lisp = cl.lisp();
                if lisp.starts_with(b"std.__1.tuple<")
                    || lisp.starts_with(b"std.__1.array<")
                    || lisp.starts_with(b"std.__1.pair<")
                {
                    use_std_get = true;
                } else {
                    return Err(Error::at(
                        b"X005",
                        &at,
                        &[b"a structured binding whose names are not its class's own fields, one each, is not in the covered C++ subset (specification section 11.4)"],
                    ));
                }
            }
        }
        let mut i = 0;
        while i < count {
            let made = self.cpp.tokens()?.length();
            self.cpp_save_word(system, &at, b"auto", b"")?;
            self.cpp_save_punctuator(system, &at, b"&")?;
            self.cpp_save_word(system, &at, &names[i][..lengths[i]], b"")?;
            self.cpp_save_punctuator(system, &at, b"=")?;
            if use_std_get {
                let mut index = [0u8; 20];
                let ki = cap_common::text::number::decimal(i as u64, &mut index);
                self.cpp_save_word(system, &at, b"std", b"")?;
                self.cpp_save_punctuator(system, &at, b":")?;
                self.cpp_save_punctuator(system, &at, b":")?;
                self.cpp_save_word(system, &at, b"get", b"")?;
                self.cpp_save_punctuator(system, &at, b"<")?;
                let mut t = at;
                t.kind = crate::lex::kind::Kind::Number;
                self.cpp_save_spelled(system, &mut t, &index[..ki])?;
                self.cpp_save_punctuator(system, &at, b">")?;
                self.cpp_save_punctuator(system, &at, b"(")?;
                self.cpp_save_word(system, &at, BIND, n)?;
                self.cpp_save_punctuator(system, &at, b")")?;
            } else {
                self.cpp_save_word(system, &at, BIND, n)?;
                if class != NONE {
                    let m = self.cpp.member_at(fields[i]);
                    self.cpp_save_punctuator(system, &at, b".")?;
                    self.cpp_save_word(system, &at, m.name(), b"")?;
                } else {
                    let mut index = [0u8; 20];
                    let k = cap_common::text::number::decimal(i as u64, &mut index);
                    self.cpp_save_punctuator(system, &at, b"[")?;
                    let mut t = at;
                    t.kind = crate::lex::kind::Kind::Number;
                    self.cpp_save_spelled(system, &mut t, &index[..k])?;
                    self.cpp_save_punctuator(system, &at, b"]")?;
                }
            }
            self.cpp_save_punctuator(system, &at, b";")?;
            let end = self.cpp.tokens()?.length();
            self.cpp_replay(system, made, end, NONE)?;
            self.write(system, b"\n")?;
            self.declaration(system)?;
            i += 1;
        }
        Ok(true)
    }
}
