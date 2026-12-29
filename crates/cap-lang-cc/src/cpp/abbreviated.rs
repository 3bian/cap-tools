// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::keyword::Keyword;
use crate::lex::kind::Kind;
use crate::parse::parser::Parser;

use super::lambdas::AUTO;
use super::state::{AUTOS, PARAMETERS, Template};
use super::support::Line;

const FORWARD: u8 = 0;

impl Parser {
    pub(crate) fn cpp_abbreviated(&mut self, system: &mut System) -> Result<(), Error> {
        let token = self.t;
        if self.template_count_full() {
            return Err(Error::at(
                b"R010",
                &token,
                &[b"too many templates (TEMPLATES)"],
            ));
        }
        let mut tp = Template::new(token, self.cpp.namespace);
        if self.function_template(system, &mut tp)? {
            return Err(self.cpp_not_covered(
                b"a member of a class template with `auto` parameters defined outside it",
            ));
        }
        let t = match self.cpp.push_template(&tp) {
            Some(i) => i,
            None => {
                return Err(Error::at(
                    b"R010",
                    &token,
                    &[b"too many templates (TEMPLATES)"],
                ));
            }
        };
        self.template_generic(system, &tp, t)
    }

    pub(crate) fn cpp_abbreviated_ahead(&mut self, system: &mut System) -> Result<bool, Error> {
        let start = self.cpp_record(system)?;
        let mut found = false;
        let mut depth = 0u32;
        let mut clause = false;
        let mut after_word = false;
        let mut seen = 0u32;
        while self.t.kind != Kind::End && seen < 4096 {
            seen += 1;
            if depth == 0 {
                if self.is(b";") || self.is(b"{") || self.is(b"=") {
                    break;
                }
                if self.is(b"(") {
                    clause = after_word;
                    depth = 1;
                    self.advance(system)?;
                    continue;
                }
            } else if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                depth += 1;
            } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                depth -= 1;
                if depth == 0 && clause {
                    break;
                }
            } else if depth == 1
                && clause
                && (self.is_keyword(Keyword::Auto) || self.is_keyword(Keyword::AutoType))
                && self.text() == b"auto"
            {
                found = true;
                break;
            }
            after_word = depth == 0
                && (self.t.kind == Kind::Identifier || self.t.kind == Kind::TypedefName)
                && !not_declarator(self.text());
            self.advance(system)?;
        }
        let r = self.cpp_range(start);
        self.cpp_replay(system, r.start, r.end, super::state::NONE)?;
        Ok(found)
    }

    pub(crate) fn cpp_auto_token(&mut self, t: &mut crate::lex::token::Token, at: u64) {
        let mut i = 0;
        while i < self.cpp.auto_count {
            let (where_, n) = self.cpp.autos[i];
            if where_ == at {
                if n == FORWARD {
                    self.pp.text[0] = b'&';
                    t.length = 1;
                    self.cpp.forward_parameter = self.cpp.dependent;
                } else {
                    let mut name = Line::new();
                    name.put(AUTO);
                    name.number(n as u64);
                    let k = name.get().len();
                    self.pp.text[..k].copy_from_slice(name.get());
                    t.length = k;
                    t.kind = Kind::Identifier;
                }
                return;
            }
            i += 1;
        }
    }

    pub(crate) fn cpp_note_autos(
        &mut self,
        system: &mut System,
        tp: &mut Template,
    ) -> Result<(), Error> {
        let kept = self.cpp_keep_spelling();
        let r = self.note_autos(system, tp);
        self.cpp_restore_spelling(&kept);
        r
    }

    fn note_auto(&mut self, t: &crate::lex::token::Token, at: u64, n: u8) -> Result<(), Error> {
        if self.cpp.auto_count == AUTOS {
            return Err(Error::at(
                b"R010",
                t,
                &[b"too many `auto` parameters of function templates (AUTOS)"],
            ));
        }
        self.cpp.autos[self.cpp.auto_count] = (at, n);
        self.cpp.auto_count += 1;
        Ok(())
    }

    fn note_autos(&mut self, system: &mut System, tp: &mut Template) -> Result<(), Error> {
        let mut at = tp.tokens.start;
        let mut depth = 0u32;
        let mut clause = false;
        let mut after_word = false;
        let mut after_auto = false;
        let mut n = 0usize;
        while at < tp.tokens.end {
            let (t, next) = self.cpp_load(system, at)?;
            let here = at;
            at = next;
            let mut word = [0u8; 16];
            let k = t.length.min(16);
            word[..k].copy_from_slice(&self.pp.text[..k]);
            let text = &word[..if t.length > 16 { 0 } else { k }];
            let punctuator = t.kind == Kind::Punctuator;
            let forward = after_auto && punctuator && text == b"&&";
            after_auto = false;
            if depth == 0 {
                if punctuator && (text == b";" || text == b"{" || text == b"=") {
                    break;
                }
                if punctuator && text == b"(" {
                    clause = after_word;
                    depth = 1;
                    continue;
                }
            } else if punctuator && (text == b"(" || text == b"[" || text == b"{") {
                depth += 1;
            } else if punctuator && (text == b")" || text == b"]" || text == b"}") {
                depth -= 1;
                if depth == 0 && clause {
                    break;
                }
            } else if depth == 1
                && clause
                && (t.kind == Kind::Keyword || t.kind == Kind::Identifier)
                && text == b"auto"
            {
                if tp.count == PARAMETERS {
                    return Err(Error::at(
                        b"R010",
                        &t,
                        &[b"a function template has too many parameters (PARAMETERS)"],
                    ));
                }
                n += 1;
                let mut name = Line::new();
                name.put(AUTO);
                name.number(n as u64);
                tp.parameters[tp.count] = self.pp.intern(system, name.get())?;
                tp.count += 1;
                self.note_auto(&t, here, n as u8)?;
                let mut peek = at;
                while peek < tp.tokens.end {
                    let (pt, pnext) = self.cpp_load(system, peek)?;
                    let pk = pt.length.min(16);
                    let mut pword = [0u8; 16];
                    pword[..pk].copy_from_slice(&self.pp.text[..pk]);
                    let ptext = &pword[..if pt.length > 16 { 0 } else { pk }];
                    if pt.kind == Kind::Punctuator && ptext == b"..." {
                        tp.pack = tp.count - 1;
                        break;
                    }
                    if (pt.kind == Kind::Punctuator
                        && (ptext == b"&" || ptext == b"&&" || ptext == b"*"))
                        || (pt.kind == Kind::Keyword && (ptext == b"const" || ptext == b"volatile"))
                    {
                        peek = pnext;
                        continue;
                    }
                    break;
                }
                after_auto = true;
            } else if forward {
                self.note_auto(&t, here, FORWARD)?;
            }
            after_word = depth == 0
                && (t.kind == Kind::Identifier || t.kind == Kind::TypedefName)
                && !not_declarator(text);
        }
        Ok(())
    }
}

fn not_declarator(text: &[u8]) -> bool {
    text == b"decltype"
        || text == b"alignas"
        || text == b"__attribute__"
        || text == b"__declspec"
        || text == b"noexcept"
}
