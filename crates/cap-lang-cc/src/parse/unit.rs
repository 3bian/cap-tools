// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::declarations::Specifiers;
use super::parser::Parser;
use crate::error::Error;
use crate::lex::keyword::Keyword;
use crate::lex::kind::Kind;
use cap_common::system::system::System;

impl Parser {
    pub fn translation_unit(&mut self, system: &mut System) -> Result<(), Error> {
        self.advance(system)?;
        while self.t.kind != Kind::End {
            if self.dialect.cpp {
                self.hold += 1;
            }
            self.external_declaration(system)?;
            if self.dialect.cpp {
                self.hold -= 1;
            }
            self.flush(system)?;
            if self.dialect.cpp {
                self.cpp_after(system)?;
            }
        }
        Ok(())
    }

    pub fn external_declaration(&mut self, system: &mut System) -> Result<(), Error> {
        if self.is(b";") {
            return self.advance(system);
        }
        if self.is_keyword(Keyword::Extension) {
            self.advance(system)?;
            return self.external_declaration(system);
        }
        if self.dialect.cpp && self.cpp_external(system)? {
            return Ok(());
        }
        self.loc(system)?;
        if self.is_keyword(Keyword::StaticAssert) {
            self.static_assert_declaration(system)?;
            return self.write(system, b"\n");
        }
        if self.is_keyword(Keyword::Asm) {
            self.asm_statement(system)?;
            return self.write(system, b"\n");
        }
        if self.t.kind == Kind::Identifier
            && !self.is_imaginary()
            && !(self.dialect.cpp && self.cpp_type_word())
        {
            let (w, n) = self.pp.word(&self.t);
            if (self.dialect.foreign)(&w[..n]) {
                return Err(Error::at(
                    b"X005",
                    &self.t,
                    &[
                        b"`",
                        &w[..n],
                        b"` begins a construct of another language, which is not covered",
                    ],
                ));
            }
            return Err(Error::at(
                b"X006",
                &self.t,
                &[b"unknown type name `", &w[..n], b"`"],
            ));
        }
        let mut s = Specifiers::new(self.mark());
        self.declaration_specifiers(system, &mut s)?;
        if self.is(b";") {
            self.out.remove(system, s.start, s.end)?;
            return self.advance(system);
        }
        let (c, function) = self.init_declarator(system, &s)?;
        if self.dialect.cpp && self.cpp_member_definition(system, &s)? {
            return Ok(());
        }
        let r = self.declaration_end(system, &s, c, function);
        self.cpp_outside_namespace_end();
        r
    }

    fn declaration_end(
        &mut self,
        system: &mut System,
        s: &Specifiers,
        c: u64,
        function: bool,
    ) -> Result<(), Error> {
        if self.is(b"{") {
            return self.function_definition(system, s, c, function);
        }
        while self.is(b",") {
            self.advance(system)?;
            self.write(system, b"\n")?;
            self.init_declarator(system, s)?;
        }
        self.expect(system, b";")?;
        self.out.remove(system, s.start, s.end)?;
        self.write(system, b"\n")
    }

    pub fn function_definition(
        &mut self,
        system: &mut System,
        s: &Specifiers,
        c: u64,
        function: bool,
    ) -> Result<(), Error> {
        self.out.remove(system, s.start, s.end)?;
        let c = c - (s.end - s.start);
        if function {
            let end = self.mark();
            self.out.truncate(end - 1);
            self.out.remove(system, c + 1, c + 8)?;
            self.wrap(system, c + 1, b"defn")?;
        } else {
            self.wrap(system, c, b"(defun-not-a-function ")?;
        }
        self.write(system, b" ")?;
        self.function_name_length = 0;
        if function {
            let mut head = [0u8; 160];
            let n = ((self.mark() - c) as usize).min(160);
            self.out.copy(system, c, &mut head[..n])?;
            let mut pos: Option<usize> = None;
            let mut wi = 0;
            while wi + 6 <= n {
                if &head[wi..wi + 6] == b"(defn " {
                    pos = Some(wi);
                    break;
                }
                wi += 1;
            }
            if let Some(at) = pos {
                let mut k = at + 6;
                let mut l = 0;
                while k < n
                    && head[k] != b' '
                    && head[k] != b'{'
                    && head[k] != b'\n'
                    && head[k] != b'['
                    && l < 128
                {
                    self.function_name[l] = head[k];
                    l += 1;
                    k += 1;
                }
                self.function_name_length = l;
            }
        }
        if self.dialect.cpp && function {
            self.cpp_body(system, c)?;
        }
        self.entering_fn_body = function;
        let body_res = self.compound_statement(system);
        self.entering_fn_body = false;
        body_res?;
        self.function_name_length = 0;
        self.write(system, b")\n")
    }
}
