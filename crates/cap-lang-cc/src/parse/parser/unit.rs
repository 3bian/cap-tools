// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::keyword::Keyword;
use crate::lex::kind::Kind;
use crate::parse::specifiers::Specifiers;

use super::Parser;

impl Parser {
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
        self.function_name.clear();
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
                while k < n
                    && head[k] != b' '
                    && head[k] != b'{'
                    && head[k] != b'\n'
                    && head[k] != b'['
                    && self.function_name.len() < 128
                {
                    let _ = self.function_name.push(head[k]);
                    k += 1;
                }
            }
        }
        if self.dialect.cpp && function {
            self.cpp_body(system, c)?;
        }
        let body_res = self.compound_statement_in(system, self.ctx.with_entering_fn_body(function));
        self.function_name.clear();
        body_res?;
        self.write(system, b")\n")
    }

    pub fn translation_unit(&mut self, system: &mut System) -> Result<(), Error> {
        self.advance(system)?;
        while self.t.kind != Kind::End {
            if self.dialect.cpp {
                self.hold += 1;
            }
            let res = self.external_declaration(system);
            if self.dialect.cpp {
                self.hold -= 1;
            }
            res?;
            self.flush(system)?;
            if self.dialect.cpp {
                self.cpp_after(system)?;
            }
        }
        Ok(())
    }

    fn declaration_end(
        &mut self,
        system: &mut System,
        s: &Specifiers,
        c: u64,
        function: bool,
    ) -> Result<(), Error> {
        if !self.dialect.cpp
            && function
            && self.kr_param_count > 0
            && !self.is(b"{")
            && !self.is(b",")
            && !self.is(b";")
        {
            self.kr_parameter_declarations(system, c)?;
        }
        self.kr_param_count = 0;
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

    fn kr_parameter_declarations(&mut self, system: &mut System, c: u64) -> Result<(), Error> {
        let mut types = [[0u8; 256]; 32];
        let mut type_lens = [0usize; 32];
        let count = self.kr_param_count;
        while !self.is(b"{") && self.t.kind != Kind::End {
            let m = self.mark();
            let mut ps = Specifiers::new(m);
            self.declaration_specifiers(system, &mut ps)?;
            loop {
                let d0 = self.mark();
                self.out.duplicate(system, ps.type_start, ps.end)?;
                let dn = self.mark() - d0;
                let mut pname = crate::parse::name::Name::new();
                self.declarator(system, d0, dn, &mut pname)?;
                let d1 = self.mark();
                if pname.given {
                    let spelling = pname.spelling();
                    let mut i = 0;
                    while i < count {
                        if &self.kr_param_names[i][..self.kr_param_lens[i]] == spelling {
                            let len = ((d1 - d0) as usize).min(256);
                            self.out.copy(system, d0, &mut types[i][..len])?;
                            type_lens[i] = len;
                            break;
                        }
                        i += 1;
                    }
                }
                self.out.truncate(d0);
                if !self.is(b",") {
                    break;
                }
                self.advance(system)?;
            }
            self.expect(system, b";")?;
            self.out.truncate(m);
        }
        let end = self.mark();
        let total = ((end - c) as usize).min(4096);
        let mut head = [0u8; 4096];
        self.out.copy(system, c, &mut head[..total])?;
        let mut open = None;
        let mut close = None;
        let mut i = 0;
        let mut brace_depth = 0u32;
        while i < total {
            let b = head[i];
            if b == b'{' {
                brace_depth += 1;
            } else if b == b'}' && brace_depth > 0 {
                brace_depth -= 1;
            } else if b == b'[' && brace_depth == 0 {
                open = Some(i);
                let mut j = i + 1;
                let mut sq = 1u32;
                while j < total && sq > 0 {
                    if head[j] == b'[' {
                        sq += 1;
                    } else if head[j] == b']' {
                        sq -= 1;
                        if sq == 0 {
                            close = Some(j);
                            break;
                        }
                    }
                    j += 1;
                }
                break;
            }
            i += 1;
        }
        if let (Some(o), Some(cl)) = (open, close) {
            let mut replacement = [0u8; 4096];
            let mut rn = 0usize;
            let mut k = 0;
            while k < count {
                if k > 0 && rn + 2 <= replacement.len() {
                    replacement[rn] = b',';
                    replacement[rn + 1] = b' ';
                    rn += 2;
                }
                let nl = self.kr_param_lens[k];
                if rn + nl + 1 <= replacement.len() {
                    replacement[rn..rn + nl].copy_from_slice(&self.kr_param_names[k][..nl]);
                    rn += nl;
                    replacement[rn] = b' ';
                    rn += 1;
                }
                let tslice: &[u8] = if type_lens[k] > 0 {
                    &types[k][..type_lens[k]]
                } else {
                    b"int"
                };
                if rn + tslice.len() <= replacement.len() {
                    replacement[rn..rn + tslice.len()].copy_from_slice(tslice);
                    rn += tslice.len();
                }
                k += 1;
            }
            self.out.remove(system, c + o as u64 + 1, c + cl as u64)?;
            self.out
                .insert(system, c + o as u64 + 1, &replacement[..rn])?;
        }
        Ok(())
    }
}
