// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod directives;
mod expansion;
mod pragmas;

use cap_common::system::system::System;
use cap_common::text::name::Name;
use cap_common::text::names::Names;

use crate::buffer::Buffer;
use crate::error::Error;
use crate::lex::kind::Kind;
use crate::lex::token::{NO_NAME, TEXT, Token, WORD};
use crate::parse::dialect::Dialect;

use super::builtin::{Builtin, NAMES};
use super::condition::Condition;
use super::definition::Definition;
use super::expander::{Expander, Frame, NO_MACRO};
use super::includes::{Includes, NOT_FOUND, PATH};
use super::macros::Macros;
use super::origins::Origins;

pub const ARGUMENTS: usize = 130;
pub const CONDITIONS: usize = 256;
pub const PACK_STACK: usize = 64;

pub struct Preprocessor {
    pub names: Names,
    pub includes: Includes,
    pub macros: Macros,
    pub expander: Expander,
    pub invocation: u64,
    pub origins: Origins,
    pub dialect: &'static Dialect,
    pub text: [u8; TEXT],
    taken: [bool; CONDITIONS],
    otherwise: [bool; CONDITIONS],
    opened: [Token; CONDITIONS],
    pub conditions: usize,
    pub in_if: bool,
    pub assembly: bool,
    counter: u64,
    pub signed_char: bool,
    pub has_conditions: Option<super::predefined::Conditions>,
    directory: [u8; PATH],
    directory_length: usize,
    pub pages: u32,
    pub base: u32,
    omitted: bool,
    pub pack: u32,
    pack_aligns: [u32; PACK_STACK],
    pack_ids: [u32; PACK_STACK],
    pack_depth: usize,
    pub fenv_access: u8,
    pub fp_contract: u8,
    pub cx_limited_range: u8,
    queued: Option<Token>,
    queued_text: [u8; WORD],
}

impl Preprocessor {
    pub fn defined(&mut self, system: &mut System, name: &[u8]) -> Result<bool, Error> {
        if Condition::operator(name, self.dialect.cpp) && name != b"defined" {
            return Ok(true);
        }
        let n = self.lookup(system, name)?;
        if n == NO_NAME {
            return Ok(false);
        }
        Ok(self.macros.find(system, n)?.is_some())
    }

    pub fn enter(
        &mut self,
        system: &mut System,
        path: &[u8],
        handle: Option<cap_common::system::file::File>,
    ) -> Result<bool, Error> {
        let file = self.intern(system, path)? + 1;
        if self.base == 0 {
            self.base = file;
        }
        let ok = match handle {
            Some(h) => {
                self.includes
                    .enter_file(system, h, file, NOT_FOUND, self.conditions, self.pages)?
            }
            None => {
                self.includes
                    .enter(system, path, file, NOT_FOUND, self.conditions, self.pages)?
            }
        };
        if ok {
            self.origins.file(system, &mut self.names, file)?;
        }
        Ok(ok)
    }

    pub fn finish(&mut self, system: &mut System) {
        self.includes.finish(system);
        self.macros.finish(system);
        self.expander.finish(system);
        self.names.finish(system);
    }

    pub fn intern(&mut self, system: &mut System, word: &[u8]) -> Result<u32, Error> {
        match self
            .names
            .add(system, &self.directory[..self.directory_length], word)
        {
            Ok(n) => Ok(n.index),
            Err(e) => Err(Error::window(e)),
        }
    }

    pub fn lookup(&mut self, system: &mut System, word: &[u8]) -> Result<u32, Error> {
        match self.names.find(system, word) {
            Ok(Some(n)) => Ok(n.index),
            Ok(None) => Ok(NO_NAME),
            Err(e) => Err(Error::window(e)),
        }
    }

    pub fn new(
        system: &mut System,
        directory: &[u8],
        pages: u32,
        dialect: &'static Dialect,
        origins: Origins,
    ) -> Result<Preprocessor, Error> {
        let big_pages = if pages == cap_common::window::window::DEFAULT_PAGES {
            128
        } else {
            pages
        };
        let names = match Names::new(system, directory, big_pages) {
            Ok(n) => n,
            Err(e) => return Err(Error::window(e)),
        };
        let includes = Includes::new(system, directory, pages)?;
        let macros = Macros::new(system, directory, big_pages)?;
        let tokens = Buffer::new(system, directory, pages)?;
        let expanded = Buffer::new(system, directory, pages)?;
        let mut d = [0u8; PATH];
        let n = if directory.len() < PATH {
            directory.len()
        } else {
            0
        };
        d[..n].copy_from_slice(&directory[..n]);
        let mut p = Preprocessor {
            names,
            includes,
            macros,
            expander: Expander::new(tokens, expanded),
            invocation: 0,
            assembly: false,
            origins,
            dialect,
            text: [0; TEXT],
            taken: [false; CONDITIONS],
            otherwise: [false; CONDITIONS],
            opened: [Token::new(Kind::End); CONDITIONS],
            conditions: 0,
            in_if: false,
            counter: 0,
            signed_char: false,
            has_conditions: None,
            directory: d,
            directory_length: n,
            pages,
            base: 0,
            omitted: false,
            pack: 0,
            pack_aligns: [0; PACK_STACK],
            pack_ids: [NO_NAME; PACK_STACK],
            pack_depth: 0,
            fenv_access: 0,
            fp_contract: 0,
            cx_limited_range: 0,
            queued: None,
            queued_text: [0; WORD],
        };
        let mut i = 0;
        while i < NAMES.len() {
            let name = p.intern(system, NAMES[i].0)?;
            let start = p.macros.begin(system)?;
            let mut def = Definition::new();
            def.builtin = NAMES[i].1;
            def.function_like = false;
            p.macros.define(system, name, start, def)?;
            i += 1;
        }
        Ok(p)
    }

    pub fn next(&mut self, system: &mut System) -> Result<Token, Error> {
        loop {
            let mut t = self.read(system)?;
            if t.kind != Kind::Identifier {
                return Ok(t);
            }
            let (spelled, length) = self.word(&t);
            t.name = self.lookup(system, &spelled[..length])?;
            if t.noexpand || t.name == NO_NAME {
                return Ok(t);
            }
            if self.in_if && Condition::operator(&spelled[..length], self.dialect.cpp) {
                return Ok(t);
            }
            let d = match self.macros.find(system, t.name)? {
                Some(d) => d,
                None => return Ok(t),
            };
            if self.expander.disabled(t.name) {
                t.noexpand = true;
                return Ok(t);
            }
            if d.builtin != Builtin::None {
                self.builtin(system, d.builtin, &t)?;
                continue;
            }
            if d.function_like {
                let mut saved = [0u8; WORD];
                let n = t.length;
                saved[..n].copy_from_slice(&self.text[..n]);
                let after = self.read(system)?;
                let call = is(&self.text, &after, b"(");
                if !call && after.kind != Kind::End {
                    self.hand_back(system, &after)?;
                }
                self.text[..n].copy_from_slice(&saved[..n]);
                if !call {
                    return Ok(t);
                }
            }
            self.expand(system, &d, &t)?;
        }
    }

    pub fn read(&mut self, system: &mut System) -> Result<Token, Error> {
        loop {
            if self.expander.depth > 0 {
                let top = self.expander.depth - 1;
                let f = self.expander.frames[top];
                if f.cursor < f.end {
                    let mut t = Token::new(Kind::End);
                    let next = Expander::read(
                        system,
                        &mut self.expander.tokens,
                        f.cursor,
                        &mut t,
                        &mut self.text,
                    )?;
                    self.expander.frames[top].cursor = next;
                    if t.kind == Kind::Placemarker {
                        continue;
                    }
                    self.invocation = self.expander.invocations;
                    return Ok(t);
                }
                if f.barrier {
                    return Ok(self.end_token());
                }
                self.expander.pop();
                continue;
            }
            self.invocation = 0;
            return self.file_token(system);
        }
    }

    pub fn short_wchar(&self) -> bool {
        match &self.has_conditions {
            Some(c) => c.short_wchar,
            None => false,
        }
    }

    pub fn spelling(
        &mut self,
        system: &mut System,
        name: u32,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        match self.names.get(system, Name { index: name }, out) {
            Ok(n) => Ok(n),
            Err(e) => Err(Error::window(e)),
        }
    }

    pub fn word(&self, t: &Token) -> ([u8; WORD], usize) {
        let mut w = [0u8; WORD];
        let n = if t.length <= WORD { t.length } else { WORD };
        w[..n].copy_from_slice(&self.text[..n]);
        (w, n)
    }

    fn end_token(&self) -> Token {
        let mut t = Token::new(Kind::End);
        if self.includes.depth > 0 {
            t.file = self.includes.files[self.includes.depth - 1];
        }
        t
    }

    fn extend_ucn_ident(
        &mut self,
        system: &mut System,
        n: &mut usize,
        at: &Token,
    ) -> Result<(), Error> {
        loop {
            let next = match self.includes.top() {
                Some(lexer) => lexer.source.peek(system)?,
                None => None,
            };
            match next {
                Some(b'\\') => {
                    let is_ucn = match self.includes.top() {
                        Some(lexer) => match lexer.source.second(system)? {
                            Some(b'u') | Some(b'U') => true,
                            _ => false,
                        },
                        None => false,
                    };
                    if !is_ucn {
                        break;
                    }
                    if let Some(lexer) = self.includes.top() {
                        lexer.source.next(system)?;
                    }
                    self.read_ucn_into(system, n, at)?;
                }
                Some(c) if crate::lex::lexer::word_byte(c) => {
                    if *n >= WORD {
                        return Err(Error::at(b"R010", at, &[b"token longer than the limit"]));
                    }
                    if let Some(lexer) = self.includes.top() {
                        lexer.source.next(system)?;
                    }
                    self.text[*n] = c;
                    *n += 1;
                }
                _ => break,
            }
        }
        Ok(())
    }

    fn file_token(&mut self, system: &mut System) -> Result<Token, Error> {
        if let Some(qt) = self.queued.take() {
            let n = if qt.length <= WORD { qt.length } else { WORD };
            self.text[..n].copy_from_slice(&self.queued_text[..n]);
            return Ok(qt);
        }
        loop {
            let directive = match self.includes.top() {
                Some(l) => l.directive,
                None => return Ok(self.end_token()),
            };
            let t = self.raw(system)?;
            if t.kind == Kind::End {
                let level = self.includes.depth - 1;
                if self.conditions > self.includes.conditions[level] {
                    let open = self.opened[self.conditions - 1];
                    return Err(Error::at(
                        b"X007",
                        &open,
                        &[b"unterminated conditional directive"],
                    ));
                }
                if self.includes.depth > 1 {
                    self.includes.leave(system);
                    continue;
                }
                return Ok(t);
            }
            if !directive && t.first && is(&self.text, &t, b"#") {
                if let Some(passed) = self.directive(system, t)? {
                    return Ok(passed);
                }
                continue;
            }
            return Ok(t);
        }
    }

    fn hand_back(&mut self, system: &mut System, t: &Token) -> Result<(), Error> {
        let start = self.expander.tokens.length();
        Expander::write(system, &mut self.expander.tokens, t, &self.text)?;
        let end = self.expander.tokens.length();
        self.expander.push(
            Frame {
                start,
                cursor: start,
                end,
                name: NO_MACRO,
                barrier: false,
                owned: true,
            },
            t,
        )
    }

    fn raw(&mut self, system: &mut System) -> Result<Token, Error> {
        let mut t = match self.includes.top() {
            Some(lexer) => lexer.token(system, &mut self.text)?,
            None => return Ok(self.end_token()),
        };
        if !self.assembly {
            if t.kind == Kind::Other && t.length == 1 && self.text[0] == b'\\' {
                let is_ucn = match self.includes.top() {
                    Some(lexer) => match lexer.source.peek(system)? {
                        Some(b'u') | Some(b'U') => true,
                        _ => false,
                    },
                    None => false,
                };
                if is_ucn {
                    let mut n = 0;
                    self.read_ucn_into(system, &mut n, &t)?;
                    self.extend_ucn_ident(system, &mut n, &t)?;
                    t.kind = Kind::Identifier;
                    t.keyword = crate::lex::keyword::Keyword::None;
                    t.length = n;
                }
            } else if t.kind == Kind::Identifier {
                let has_ucn = match self.includes.top() {
                    Some(lexer) => {
                        lexer.source.peek(system)? == Some(b'\\')
                            && match lexer.source.second(system)? {
                                Some(b'u') | Some(b'U') => true,
                                _ => false,
                            }
                    }
                    None => false,
                };
                if has_ucn {
                    let mut n = t.length;
                    self.extend_ucn_ident(system, &mut n, &t)?;
                    t.length = n;
                }
            }
        }
        Ok(t)
    }

    fn read_ucn_into(
        &mut self,
        system: &mut System,
        n: &mut usize,
        at: &Token,
    ) -> Result<(), Error> {
        let kind = match self.includes.top() {
            Some(lexer) => lexer.source.next(system)?,
            None => None,
        };
        let digits = match kind {
            Some(b'u') => 4usize,
            Some(b'U') => 8usize,
            _ => {
                return Err(Error::at(
                    b"X007",
                    at,
                    &[b"incomplete universal character name"],
                ));
            }
        };
        let mut code: u32 = 0;
        let mut k = 0;
        while k < digits {
            let b = match self.includes.top() {
                Some(lexer) => lexer.source.next(system)?,
                None => None,
            };
            let d = match b {
                Some(c) if c.is_ascii_digit() => (c - b'0') as u32,
                Some(c) if (b'a'..=b'f').contains(&c) => (c - b'a') as u32 + 10,
                Some(c) if (b'A'..=b'F').contains(&c) => (c - b'A') as u32 + 10,
                _ => {
                    return Err(Error::at(
                        b"X007",
                        at,
                        &[b"incomplete universal character name"],
                    ));
                }
            };
            code = (code << 4) | d;
            k += 1;
        }
        let valid = (code >= 0xA0 || code == 0x24 || code == 0x40 || code == 0x60)
            && !(code >= 0xD800 && code <= 0xDFFF)
            && code <= 0x10FFFF;
        if !valid {
            return Err(Error::at(
                b"X007",
                at,
                &[b"invalid universal character name"],
            ));
        }
        let hex = b"0123456789abcdef";
        if code == 0x24 {
            if *n >= WORD {
                return Err(Error::at(b"R010", at, &[b"token longer than the limit"]));
            }
            self.text[*n] = b'$';
            *n += 1;
        } else if code <= 0xFFFF {
            if *n + 7 > WORD {
                return Err(Error::at(b"R010", at, &[b"token longer than the limit"]));
            }
            self.text[*n] = b'_';
            self.text[*n + 1] = b'_';
            self.text[*n + 2] = b'u';
            self.text[*n + 3] = hex[((code >> 12) & 0xF) as usize];
            self.text[*n + 4] = hex[((code >> 8) & 0xF) as usize];
            self.text[*n + 5] = hex[((code >> 4) & 0xF) as usize];
            self.text[*n + 6] = hex[(code & 0xF) as usize];
            *n += 7;
        } else {
            if *n + 11 > WORD {
                return Err(Error::at(b"R010", at, &[b"token longer than the limit"]));
            }
            self.text[*n] = b'_';
            self.text[*n + 1] = b'_';
            self.text[*n + 2] = b'U';
            let mut shift = 28u32;
            let mut j = 3;
            while j < 11 {
                self.text[*n + j] = hex[((code >> shift) & 0xF) as usize];
                if shift >= 4 {
                    shift -= 4;
                }
                j += 1;
            }
            *n += 11;
        }
        Ok(())
    }
}

fn is(text: &[u8], t: &Token, spelling: &[u8]) -> bool {
    (t.kind == Kind::Punctuator || t.kind == Kind::Identifier) && &text[..t.length] == spelling
}
