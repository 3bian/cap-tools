// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::builtin::{Builtin, NAMES};
use super::condition::Condition;
use super::definition::{Definition, TOKEN_HEADER};
use super::expander::{Expander, Frame, HEADER, NO_MACRO};
use super::includes::{Includes, NOT_FOUND, PATH};
use super::macros::Macros;
use super::origins::Origins;
use crate::buffer::Buffer;
use crate::error::Error;
use crate::lex::kind::Kind;
use crate::lex::lexer::Lexer;
use crate::lex::source::{MEMORY, Source};
use crate::lex::token::{NO_NAME, TEXT, Token, WORD};
use crate::parse::dialect::Dialect;
use cap_common::system::system::System;
use cap_common::text::field::Field;
use cap_common::text::name::Name;
use cap_common::text::names::Names;
use cap_common::text::number::decimal;
use cap_common::text::words::copy;

pub const CONDITIONS: usize = 256;
pub const ARGUMENTS: usize = 130;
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

fn is(text: &[u8], t: &Token, spelling: &[u8]) -> bool {
    (t.kind == Kind::Punctuator || t.kind == Kind::Identifier) && &text[..t.length] == spelling
}

impl Preprocessor {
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

    pub fn word(&self, t: &Token) -> ([u8; WORD], usize) {
        let mut w = [0u8; WORD];
        let n = if t.length <= WORD { t.length } else { WORD };
        w[..n].copy_from_slice(&self.text[..n]);
        (w, n)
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

    fn end_token(&self) -> Token {
        let mut t = Token::new(Kind::End);
        if self.includes.depth > 0 {
            t.file = self.includes.files[self.includes.depth - 1];
        }
        t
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

    fn expand(&mut self, system: &mut System, d: &Definition, site: &Token) -> Result<(), Error> {
        self.expander.hold += 1;
        let mut saved = [0u8; WORD];
        let n = site.length;
        saved[..n].copy_from_slice(&self.text[..n]);
        let id = self
            .origins
            .expansion(system, &mut self.names, site, &saved[..n], d)?;
        let expanded_mark = self.expander.expanded.length();
        let mut starts = [0u64; ARGUMENTS];
        let mut ends = [0u64; ARGUMENTS];
        let mut count = 0;
        if d.function_like {
            count = self.arguments(system, d, site, &saved[..n], &mut starts, &mut ends)?;
        }
        let omitted = self.omitted;
        let mut pre_start = [0u64; ARGUMENTS];
        let mut pre_end = [0u64; ARGUMENTS];
        let mut done = [false; ARGUMENTS];
        let mut at = d.body;
        let mut previous_paste = false;
        let mut previous_hash = false;
        while at < d.end {
            let (t, param, next) = self.body_token(system, at)?;
            let paste = is(&self.text, &t, b"##");
            let hash = d.function_like && is(&self.text, &t, b"#");
            if param > 0 && !previous_paste && !previous_hash {
                let following_paste = next < d.end && self.body_is_paste(system, next)?;
                let p = param - 1;
                if !following_paste && !done[p] && p < count {
                    let (s, e) = self.argument(system, starts[p], ends[p])?;
                    pre_start[p] = s;
                    pre_end[p] = e;
                    done[p] = true;
                }
            }
            previous_paste = paste;
            previous_hash = hash;
            at = next;
        }
        let start = self.expander.tokens.length();
        self.omitted = omitted;
        self.substitute(
            system, d, site, id, &starts, &ends, count, &pre_start, &pre_end,
        )?;
        let end = self.expander.tokens.length();
        self.expander.expanded.truncate(expanded_mark);
        self.expander.hold -= 1;
        self.expander.push(
            Frame {
                start,
                cursor: start,
                end,
                name: site.name,
                barrier: false,
                owned: true,
            },
            site,
        )
    }

    fn arguments(
        &mut self,
        system: &mut System,
        d: &Definition,
        site: &Token,
        name: &[u8],
        starts: &mut [u64; ARGUMENTS],
        ends: &mut [u64; ARGUMENTS],
    ) -> Result<usize, Error> {
        let mut count = 0;
        let mut depth = 0;
        starts[0] = self.expander.tokens.length();
        loop {
            let a = self.read(system)?;
            if a.kind == Kind::End || a.kind == Kind::Line {
                return Err(Error::at(
                    b"X007",
                    site,
                    &[b"unterminated argument list invoking macro `", name, b"`"],
                ));
            }
            if is(&self.text, &a, b"(") {
                depth += 1;
            } else if is(&self.text, &a, b")") {
                if depth == 0 {
                    ends[count] = self.expander.tokens.length();
                    count += 1;
                    break;
                }
                depth -= 1;
            } else if is(&self.text, &a, b",")
                && depth == 0
                && !(d.variadic && count + 1 >= d.parameters)
            {
                if count + 2 >= ARGUMENTS {
                    return Err(Error::at(b"R010", site, &[b"too many macro arguments"]));
                }
                ends[count] = self.expander.tokens.length();
                count += 1;
                starts[count] = self.expander.tokens.length();
                continue;
            }
            let mut a = a;
            if count == 0 && starts[0] == self.expander.tokens.length() {
                a.space = false;
            }
            Expander::write(system, &mut self.expander.tokens, &a, &self.text)?;
        }
        let empty = count == 1 && starts[0] == ends[0];
        if d.parameters == 0 && empty {
            return Ok(0);
        }
        self.omitted = false;
        if d.variadic && count + 1 == d.parameters {
            self.omitted = true;
            starts[count] = ends[count - 1];
            ends[count] = ends[count - 1];
            count += 1;
        }
        if count != d.parameters {
            let mut given = [0u8; 8];
            let g = decimal(count as u64, &mut given);
            let mut wanted = [0u8; 8];
            let w = decimal(d.parameters as u64, &mut wanted);
            return Err(Error::at(
                b"X007",
                site,
                &[
                    b"macro `",
                    name,
                    b"` takes ",
                    &wanted[..w],
                    b" arguments, but ",
                    &given[..g],
                    b" were given",
                ],
            ));
        }
        Ok(count)
    }

    fn argument(&mut self, system: &mut System, start: u64, end: u64) -> Result<(u64, u64), Error> {
        let out = self.expander.expanded.length();
        let site = Token::new(Kind::End);
        self.expander.push(
            Frame {
                start,
                cursor: start,
                end,
                name: NO_MACRO,
                barrier: true,
                owned: false,
            },
            &site,
        )?;
        let barrier = self.expander.depth;
        loop {
            let t = self.next(system)?;
            if t.kind == Kind::End && self.expander.depth == barrier {
                break;
            }
            Expander::write(system, &mut self.expander.expanded, &t, &self.text)?;
        }
        self.expander.pop();
        Ok((out, self.expander.expanded.length()))
    }

    pub fn dump_macros(
        &mut self,
        system: &mut System,
        out: &mut cap_common::window::output::Output,
    ) -> Result<(), Error> {
        let count = self.names.length();
        let mut n = 0u64;
        while n < count {
            let number = n as u32;
            n += 1;
            let d = match self.macros.find(system, number)? {
                Some(d) => d,
                None => continue,
            };
            if d.builtin != Builtin::None {
                continue;
            }
            let mut name = [0u8; WORD];
            let nl = match self.names.get(system, Name { index: number }, &mut name) {
                Ok(l) => l,
                Err(e) => return Err(Error::window(e)),
            };
            let mut line = [0u8; 8192];
            let mut ll = 0;
            if !put(&mut line, &mut ll, b"#define ")
                || !put(
                    &mut line,
                    &mut ll,
                    &name[..if nl > WORD { WORD } else { nl }],
                )
            {
                continue;
            }
            if d.function_like {
                let mut params = [[0u8; 64]; 128];
                let mut lengths = [0usize; 128];
                let mut at = d.body;
                while at < d.end {
                    let (t, p, next) = self.body_token(system, at)?;
                    if p > 0 && p <= 128 && lengths[p - 1] == 0 && t.length <= 64 {
                        params[p - 1][..t.length].copy_from_slice(&self.text[..t.length]);
                        lengths[p - 1] = t.length;
                    }
                    at = next;
                }
                put(&mut line, &mut ll, b"(");
                let mut k = 0;
                while k < d.parameters && k < 128 {
                    if k > 0 {
                        put(&mut line, &mut ll, b",");
                    }
                    let last = k + 1 == d.parameters;
                    if last
                        && d.variadic
                        && (lengths[k] == 0 || &params[k][..lengths[k]] == b"__VA_ARGS__")
                    {
                        put(&mut line, &mut ll, b"...");
                    } else if lengths[k] > 0 {
                        put(&mut line, &mut ll, &params[k][..lengths[k]]);
                        if last && d.variadic {
                            put(&mut line, &mut ll, b"...");
                        }
                    } else {
                        let mut digits = [0u8; 20];
                        let dl = decimal((k + 1) as u64, &mut digits);
                        put(&mut line, &mut ll, b"__p");
                        put(&mut line, &mut ll, &digits[..dl]);
                    }
                    k += 1;
                }
                put(&mut line, &mut ll, b")");
            }
            let mut at = d.body;
            let mut first = true;
            while at < d.end {
                let (t, _, next) = self.body_token(system, at)?;
                if first || t.space {
                    put(&mut line, &mut ll, b" ");
                }
                first = false;
                put(&mut line, &mut ll, &self.text[..t.length]);
                at = next;
            }
            put(&mut line, &mut ll, b"\n");
            if let Err(e) = out.write(system, &line[..ll]) {
                return Err(Error::window(e));
            }
        }
        Ok(())
    }

    fn body_token(&mut self, system: &mut System, at: u64) -> Result<(Token, usize, u64), Error> {
        let mut h = [0u8; TOKEN_HEADER];
        self.macros.bodies.copy(system, at, &mut h)?;
        let mut t = Token::new(Kind::Punctuator);
        t.kind = match h[0] {
            0 => Kind::Character,
            2 => Kind::Identifier,
            5 => Kind::Number,
            6 => Kind::Other,
            8 => Kind::Punctuator,
            9 => Kind::StringLiteral,
            _ => Kind::Other,
        };
        t.space = h[1] & 1 != 0;
        let length =
            h[3] as usize | (h[4] as usize) << 8 | (h[5] as usize) << 16 | (h[6] as usize) << 24;
        t.length = length;
        self.macros
            .bodies
            .copy(system, at + TOKEN_HEADER as u64, &mut self.text[..length])?;
        Ok((t, h[2] as usize, at + TOKEN_HEADER as u64 + length as u64))
    }

    fn body_is_paste(&mut self, system: &mut System, at: u64) -> Result<bool, Error> {
        let mut h = [0u8; TOKEN_HEADER + 2];
        self.macros.bodies.copy(system, at, &mut h)?;
        Ok(h[0] == 8
            && h[3] == 2
            && h[4] == 0
            && h[TOKEN_HEADER] == b'#'
            && h[TOKEN_HEADER + 1] == b'#')
    }

    #[allow(clippy::too_many_arguments)]
    fn substitute(
        &mut self,
        system: &mut System,
        d: &Definition,
        site: &Token,
        id: u64,
        starts: &[u64; ARGUMENTS],
        ends: &[u64; ARGUMENTS],
        count: usize,
        pre_start: &[u64; ARGUMENTS],
        pre_end: &[u64; ARGUMENTS],
    ) -> Result<(), Error> {
        let omitted = self.omitted;
        let mut at = d.body;
        let mut last: Option<u64> = None;
        let mut paste_next = false;
        let mut first = true;
        let mut va_opt = 0usize;
        while at < d.end {
            let (mut t, param, next) = self.body_token(system, at)?;
            if d.variadic && t.kind == Kind::Identifier && is(&self.text, &t, b"__VA_OPT__") {
                let p = d.parameters - 1;
                let empty = p >= count || pre_start[p] == pre_end[p];
                let (open, _, mut after) = self.body_token(system, next)?;
                if !is(&self.text, &open, b"(") {
                    return Err(Error::at(b"X007", site, &[b"`__VA_OPT__` without '('"]));
                }
                if empty {
                    let mut depth = 1usize;
                    while depth > 0 {
                        if after >= d.end {
                            return Err(Error::at(b"X007", site, &[b"unclosed `__VA_OPT__(`"]));
                        }
                        let (u, _, n) = self.body_token(system, after)?;
                        if u.kind == Kind::Punctuator && is(&self.text, &u, b"(") {
                            depth += 1;
                        } else if u.kind == Kind::Punctuator && is(&self.text, &u, b")") {
                            depth -= 1;
                        }
                        after = n;
                    }
                } else {
                    va_opt = 1;
                }
                at = after;
                continue;
            }
            if va_opt > 0 && t.kind == Kind::Punctuator {
                if is(&self.text, &t, b"(") {
                    va_opt += 1;
                } else if is(&self.text, &t, b")") {
                    va_opt -= 1;
                    if va_opt == 0 {
                        at = next;
                        continue;
                    }
                }
            }
            if d.function_like && is(&self.text, &t, b"#") && next < d.end {
                let (_, p2, n2) = self.body_token(system, next)?;
                if p2 > 0 && p2 - 1 < count {
                    let space = if first { site.space } else { t.space };
                    let leading = first && site.first;
                    let s = self.stringify(
                        system,
                        starts[p2 - 1],
                        ends[p2 - 1],
                        site,
                        id,
                        space,
                        leading,
                    )?;
                    first = false;
                    if paste_next {
                        last = self.paste(system, last, s, site)?;
                        paste_next = false;
                    } else {
                        last = Some(s);
                    }
                    at = n2;
                    continue;
                }
            }
            if is(&self.text, &t, b"##") && t.kind == Kind::Punctuator {
                paste_next = true;
                at = next;
                continue;
            }
            if param > 0 && param - 1 < count {
                let p = param - 1;
                let following_paste = next < d.end && self.body_is_paste(system, next)?;
                let was_first = first;
                let space = if was_first { site.space } else { t.space };
                let empty = starts[p] == ends[p];
                let va = paste_next && d.variadic && p + 1 == d.parameters;
                let comma = match last {
                    Some(l) if va => self.is_comma(system, l)?,
                    _ => false,
                };
                let drop = comma && empty && (omitted || (d.parameters == 1 && self.dialect.gnu));
                let raw = comma && !empty;
                if comma && !drop {
                    paste_next = false;
                }
                if paste_next || following_paste || raw {
                    if drop {
                        if let Some(l) = last
                            && self.is_comma(system, l)?
                        {
                            self.expander.tokens.truncate(l);
                            last = None;
                        }
                        paste_next = false;
                    } else if empty {
                        if !paste_next {
                            let start = self.expander.tokens.length();
                            let mut m = Token::new(Kind::Placemarker);
                            m.file = site.file;
                            m.line = site.line;
                            m.column = site.column;
                            m.space = space;
                            m.first = was_first && site.first;
                            Expander::write(system, &mut self.expander.tokens, &m, &[])?;
                            last = Some(start);
                            first = false;
                        }
                        paste_next = false;
                    } else {
                        let mut a = starts[p];
                        let mut k = 0;
                        while a < ends[p] {
                            let mut u = Token::new(Kind::End);
                            a = Expander::read(
                                system,
                                &mut self.expander.tokens,
                                a,
                                &mut u,
                                &mut self.text,
                            )?;
                            u.first = false;
                            if k == 0 {
                                u.space = space;
                                if was_first {
                                    u.first = site.first;
                                    first = false;
                                }
                            }
                            if k == 0 && paste_next {
                                let start = self.expander.tokens.length();
                                Expander::write(system, &mut self.expander.tokens, &u, &self.text)?;
                                last = self.paste(system, last, start, site)?;
                                paste_next = false;
                            } else {
                                last = Some(self.expander.tokens.length());
                                Expander::write(system, &mut self.expander.tokens, &u, &self.text)?;
                            }
                            k += 1;
                        }
                    }
                } else {
                    let mut a = pre_start[p];
                    let mut k = 0;
                    while a < pre_end[p] {
                        let mut u = Token::new(Kind::End);
                        a = Expander::read(
                            system,
                            &mut self.expander.expanded,
                            a,
                            &mut u,
                            &mut self.text,
                        )?;
                        u.first = false;
                        if k == 0 {
                            u.space = space;
                            if was_first {
                                u.first = site.first;
                                first = false;
                            }
                        }
                        last = Some(self.expander.tokens.length());
                        Expander::write(system, &mut self.expander.tokens, &u, &self.text)?;
                        k += 1;
                    }
                }
                at = next;
                continue;
            }
            t.file = site.file;
            t.line = site.line;
            t.column = site.column;
            t.expansion = id;
            t.first = false;
            if first {
                t.space = site.space;
                t.first = site.first;
                first = false;
            }
            let start = self.expander.tokens.length();
            Expander::write(system, &mut self.expander.tokens, &t, &self.text)?;
            if paste_next {
                last = self.paste(system, last, start, site)?;
                paste_next = false;
            } else {
                last = Some(start);
            }
            at = next;
        }
        Ok(())
    }

    fn is_comma(&mut self, system: &mut System, at: u64) -> Result<bool, Error> {
        let t = Expander::head(system, &mut self.expander.tokens, at)?;
        if t.kind != Kind::Punctuator || t.length != 1 {
            return Ok(false);
        }
        Ok(self.expander.tokens.get(system, at + HEADER as u64)? == b',')
    }

    fn stringify(
        &mut self,
        system: &mut System,
        start: u64,
        end: u64,
        site: &Token,
        id: u64,
        space: bool,
        first: bool,
    ) -> Result<u64, Error> {
        let mut t = Token::new(Kind::StringLiteral);
        t.file = site.file;
        t.line = site.line;
        t.column = site.column;
        t.offset = site.offset;
        t.expansion = id;
        t.space = space;
        t.first = first;
        let at = self.expander.tokens.length();
        Expander::write(system, &mut self.expander.tokens, &t, &[])?;
        self.expander.tokens.add(system, b"\"")?;
        let mut n = 1;
        let mut a = start;
        let mut k = 0;
        let mut chunk = [0u8; 256];
        while a < end {
            let u = Expander::head(system, &mut self.expander.tokens, a)?;
            let mut from = a + HEADER as u64;
            a = from + u.length as u64;
            if k > 0 && u.space {
                self.expander.tokens.add(system, b" ")?;
                n += 1;
            }
            let quoted = u.kind == Kind::StringLiteral || u.kind == Kind::Character;
            while from < a {
                let want = if a - from > 256 {
                    256
                } else {
                    (a - from) as usize
                };
                let got = self
                    .expander
                    .tokens
                    .copy(system, from, &mut chunk[..want])?;
                let mut i = 0;
                while i < got {
                    let c = chunk[i];
                    if quoted && (c == b'"' || c == b'\\') {
                        self.expander.tokens.add(system, b"\\")?;
                        n += 1;
                    }
                    self.expander.tokens.add(system, &[c])?;
                    n += 1;
                    i += 1;
                }
                from += got as u64;
            }
            k += 1;
        }
        self.expander.tokens.add(system, b"\"")?;
        n += 1;
        if n > TEXT {
            return Err(Error::at(b"R010", site, &[b"string from # is too long"]));
        }
        Expander::set_length(system, &mut self.expander.tokens, at, n)?;
        Ok(at)
    }

    fn paste(
        &mut self,
        system: &mut System,
        left: Option<u64>,
        right: u64,
        site: &Token,
    ) -> Result<Option<u64>, Error> {
        let l = match left {
            Some(l) => l,
            None => return Ok(Some(right)),
        };
        let lt = Expander::head(system, &mut self.expander.tokens, l)?;
        let rt = Expander::head(system, &mut self.expander.tokens, right)?;
        if lt.kind == Kind::Placemarker {
            self.expander.tokens.remove(system, l, right)?;
            Expander::set_leading(system, &mut self.expander.tokens, l, lt.space, lt.first)?;
            return Ok(Some(l));
        }
        if rt.kind == Kind::Placemarker {
            self.expander.tokens.truncate(right);
            return Ok(Some(l));
        }
        let n = lt.length + rt.length;
        if n > MEMORY {
            return Err(Error::at(b"R010", site, &[b"pasted token is too long"]));
        }
        let mut joined = [0u8; MEMORY];
        self.expander
            .tokens
            .copy(system, l + HEADER as u64, &mut joined[..lt.length])?;
        self.expander
            .tokens
            .copy(system, right + HEADER as u64, &mut joined[lt.length..n])?;
        let mut lexer = Lexer::new(Source::memory(&joined[..n], site.file)?);
        let p = lexer.token(system, &mut self.text)?;
        let end = lexer.token(system, &mut self.text)?;
        if p.length != n || end.kind != Kind::End || p.space {
            if self.assembly {
                Expander::set_space(system, &mut self.expander.tokens, right, false)?;
                return Ok(Some(right));
            }
            return Err(Error::at(
                b"X007",
                site,
                &[
                    b"pasting \"",
                    &joined[..lt.length],
                    b"\" and \"",
                    &joined[lt.length..n],
                    b"\" does not give a valid preprocessing token",
                ],
            ));
        }
        let mut result = lt;
        result.kind = p.kind;
        result.length = n;
        result.noexpand = false;
        self.expander.tokens.truncate(l);
        Expander::write(system, &mut self.expander.tokens, &result, &joined[..n])?;
        Ok(Some(l))
    }

    fn builtin(&mut self, system: &mut System, b: Builtin, site: &Token) -> Result<(), Error> {
        let mut out = [0u8; PATH + 8];
        let mut n = 0;
        let mut kind = Kind::StringLiteral;
        match b {
            Builtin::File | Builtin::BaseFile => {
                let file = if b == Builtin::File {
                    site.file
                } else {
                    self.base
                };
                let mut name = [0u8; PATH];
                let m = if file > 0 {
                    self.spelling(system, file - 1, &mut name)?
                } else {
                    0
                };
                out[0] = b'"';
                n = 1;
                let mut i = 0;
                while i < m && n + 3 < out.len() {
                    if name[i] == b'"' || name[i] == b'\\' {
                        out[n] = b'\\';
                        n += 1;
                    }
                    out[n] = name[i];
                    n += 1;
                    i += 1;
                }
                out[n] = b'"';
                n += 1;
            }
            Builtin::Line => {
                kind = Kind::Number;
                n = decimal(site.line as u64, &mut out);
            }
            Builtin::Counter => {
                kind = Kind::Number;
                n = decimal(self.counter, &mut out);
                self.counter += 1;
            }
            Builtin::IncludeLevel => {
                kind = Kind::Number;
                n = decimal(self.includes.depth.saturating_sub(1) as u64, &mut out);
            }
            Builtin::Date => n = copy(&mut out, b"\"Jan  1 1970\""),
            Builtin::Time => n = copy(&mut out, b"\"00:00:00\""),
            Builtin::Timestamp => n = copy(&mut out, b"\"Thu Jan  1 00:00:00 1970\""),
            Builtin::Pragma => return self.pragma_operator(system, site),
            Builtin::None => {}
        }
        let mut t = Token::new(kind);
        t.file = site.file;
        t.line = site.line;
        t.column = site.column;
        t.space = site.space;
        t.first = site.first;
        t.expansion = site.expansion;
        t.length = n;
        let start = self.expander.tokens.length();
        Expander::write(system, &mut self.expander.tokens, &t, &out)?;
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
            site,
        )
    }

    fn pragma_operator(&mut self, system: &mut System, site: &Token) -> Result<(), Error> {
        let open = self.next(system)?;
        if !is(&self.text, &open, b"(") {
            return Err(Error::at(
                b"X007",
                site,
                &[b"_Pragma takes a parenthesized string literal"],
            ));
        }
        let s = self.next(system)?;
        if s.kind != Kind::StringLiteral {
            return Err(Error::at(
                b"X007",
                site,
                &[b"_Pragma takes a parenthesized string literal"],
            ));
        }
        let mut line = [0u8; MEMORY];
        let mut n = 0;
        let p = crate::lex::literal::Literal::prefix(&self.text[..s.length]);
        let mut i = p + 1;
        while i + 1 < s.length && n < MEMORY {
            if self.text[i] == b'\\' && (self.text[i + 1] == b'"' || self.text[i + 1] == b'\\') {
                i += 1;
            }
            line[n] = self.text[i];
            n += 1;
            i += 1;
        }
        let close = self.next(system)?;
        if !is(&self.text, &close, b")") {
            return Err(Error::at(
                b"X007",
                site,
                &[b"_Pragma takes a parenthesized string literal"],
            ));
        }
        let mut lexer = Lexer::new(Source::memory(&line[..n], site.file)?);
        let first = lexer.token(system, &mut self.text)?;
        if first.kind != Kind::Identifier {
            return Ok(());
        }
        let (word, m) = self.word(&first);
        if &word[..m] == b"once" {
            let file = self.includes.files[self.includes.depth - 1];
            if file > 0 {
                self.includes.set_once(system, file - 1)?;
            }
        } else if &word[..m] == b"pack" {
            let off = lexer.source.offset() as usize;
            let rest = if off <= n { &line[off..n] } else { b"" };
            self.pragma_pack(system, rest, site)?;
        } else if &word[..m] == b"STDC" {
            let mut buf = [0u8; TEXT];
            let k = lexer.token(system, &mut buf)?;
            let mut kw = [0u8; WORD];
            let kl = if k.length <= WORD { k.length } else { WORD };
            kw[..kl].copy_from_slice(&buf[..kl]);
            let v = lexer.token(system, &mut buf)?;
            let vl = if v.length <= WORD { v.length } else { WORD };
            let mut vw = [0u8; WORD];
            vw[..vl].copy_from_slice(&buf[..vl]);
            if k.kind == Kind::Identifier && v.kind == Kind::Identifier {
                self.pragma_stdc(&kw[..kl], &vw[..vl]);
            }
        }
        Ok(())
    }

    fn skip_line(&mut self, system: &mut System) -> Result<(), Error> {
        loop {
            let t = self.raw(system)?;
            if t.kind == Kind::Line || t.kind == Kind::End {
                return Ok(());
            }
        }
    }

    fn directive(&mut self, system: &mut System, hash: Token) -> Result<Option<Token>, Error> {
        if let Some(l) = self.includes.top() {
            l.directive = true;
        }
        let t = self.raw(system)?;
        if t.kind == Kind::Line {
            return Ok(None);
        }
        if t.kind == Kind::Number {
            self.line(system, Some(t))?;
            return Ok(None);
        }
        if t.kind != Kind::Identifier {
            if self.assembly {
                self.skip_line(system)?;
                return Ok(None);
            }
            return Err(Error::at(
                b"X007",
                &t,
                &[b"invalid preprocessing directive"],
            ));
        }
        let mut word = [0u8; 16];
        let n = if t.length <= 16 { t.length } else { 0 };
        word[..n].copy_from_slice(&self.text[..n]);
        let tok_mark = self.expander.tokens.length();
        let depth_mark = self.expander.depth;
        let res = match &word[..n] {
            b"if" | b"ifdef" | b"ifndef" => {
                self.if_group(system, &t, &word[..n])?;
                Ok(None)
            }
            b"elif" => {
                self.elif_group(system, &t)?;
                Ok(None)
            }
            b"else" => {
                self.else_group(system, &t)?;
                Ok(None)
            }
            b"endif" => {
                self.endif_line(system, &t)?;
                Ok(None)
            }
            _ => self.control_line(system, &hash, &t, &word[..n]),
        };
        if let Ok(None) = res
            && self.expander.depth == depth_mark
            && self.expander.tokens.length() > tok_mark
        {
            self.expander.tokens.truncate(tok_mark);
        }
        res
    }

    fn rest_of_line(&mut self, system: &mut System) -> Result<(), Error> {
        loop {
            let t = self.raw(system)?;
            if t.kind == Kind::Line || t.kind == Kind::End {
                return Ok(());
            }
        }
    }

    fn new_line(&mut self, system: &mut System) -> Result<(), Error> {
        self.rest_of_line(system)
    }

    fn push_condition(&mut self, taken: bool, at: &Token) -> Result<(), Error> {
        if self.conditions == CONDITIONS {
            return Err(Error::at(b"R010", at, &[b"conditionals nested too deeply"]));
        }
        self.taken[self.conditions] = taken;
        self.otherwise[self.conditions] = false;
        self.opened[self.conditions] = *at;
        self.conditions += 1;
        Ok(())
    }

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

    fn if_group(&mut self, system: &mut System, at: &Token, word: &[u8]) -> Result<(), Error> {
        let value = if word == b"if" {
            Condition::run(self, system, at)?
        } else {
            let name = self.raw(system)?;
            if name.kind != Kind::Identifier {
                return Err(Error::at(
                    b"X007",
                    &name,
                    &[b"no macro name given in #ifdef directive"],
                ));
            }
            let mut spelled = [0u8; WORD];
            spelled[..name.length].copy_from_slice(&self.text[..name.length]);
            let d = self.defined(system, &spelled[..name.length])?;
            self.new_line(system)?;
            if word == b"ifdef" { d } else { !d }
        };
        self.push_condition(value, at)?;
        if !value {
            self.skip_group(system)?;
        }
        Ok(())
    }

    fn elif_group(&mut self, system: &mut System, at: &Token) -> Result<(), Error> {
        if self.conditions == 0
            || self.conditions <= self.includes.conditions[self.includes.depth - 1]
        {
            return Err(Error::at(b"X007", at, &[b"#elif without #if"]));
        }
        if self.otherwise[self.conditions - 1] {
            return Err(Error::at(b"X007", at, &[b"#elif after #else"]));
        }
        self.rest_of_line(system)?;
        self.skip_group(system)
    }

    fn else_group(&mut self, system: &mut System, at: &Token) -> Result<(), Error> {
        if self.conditions == 0
            || self.conditions <= self.includes.conditions[self.includes.depth - 1]
        {
            return Err(Error::at(b"X007", at, &[b"#else without #if"]));
        }
        if self.otherwise[self.conditions - 1] {
            return Err(Error::at(b"X007", at, &[b"#else after #else"]));
        }
        self.otherwise[self.conditions - 1] = true;
        self.new_line(system)?;
        self.skip_group(system)
    }

    fn endif_line(&mut self, system: &mut System, at: &Token) -> Result<(), Error> {
        if self.conditions == 0
            || self.conditions <= self.includes.conditions[self.includes.depth - 1]
        {
            return Err(Error::at(b"X007", at, &[b"#endif without #if"]));
        }
        self.conditions -= 1;
        self.new_line(system)
    }

    fn skip_group(&mut self, system: &mut System) -> Result<(), Error> {
        let mut depth = 0;
        if let Some(l) = self.includes.top() {
            l.skipping = true;
        }
        let result = self.skip_lines(system, &mut depth);
        if let Some(l) = self.includes.top() {
            l.skipping = false;
        }
        result
    }

    fn skip_lines(&mut self, system: &mut System, depth: &mut usize) -> Result<(), Error> {
        loop {
            let t = self.raw(system)?;
            if t.kind == Kind::End {
                let open = self.opened[self.conditions - 1];
                return Err(Error::at(
                    b"X007",
                    &open,
                    &[b"unterminated conditional directive"],
                ));
            }
            if !(t.first && is(&self.text, &t, b"#")) {
                continue;
            }
            if let Some(l) = self.includes.top() {
                l.directive = true;
            }
            let d = self.raw(system)?;
            if d.kind == Kind::Line {
                continue;
            }
            let mut word = [0u8; 16];
            let n = if d.kind == Kind::Identifier && d.length <= 16 {
                d.length
            } else {
                0
            };
            word[..n].copy_from_slice(&self.text[..n]);
            match &word[..n] {
                b"if" | b"ifdef" | b"ifndef" => *depth += 1,
                b"endif" if *depth > 0 => *depth -= 1,
                b"endif" => {
                    self.conditions -= 1;
                    return self.new_line(system);
                }
                b"else" if *depth == 0 => {
                    let c = self.conditions - 1;
                    if self.otherwise[c] {
                        return Err(Error::at(b"X007", &d, &[b"#else after #else"]));
                    }
                    self.otherwise[c] = true;
                    if !self.taken[c] {
                        self.taken[c] = true;
                        return self.new_line(system);
                    }
                }
                b"elif" if *depth == 0 => {
                    let c = self.conditions - 1;
                    if self.otherwise[c] {
                        return Err(Error::at(b"X007", &d, &[b"#elif after #else"]));
                    }
                    if !self.taken[c] {
                        if let Some(l) = self.includes.top() {
                            l.skipping = false;
                        }
                        let value = Condition::run(self, system, &d)?;
                        if value {
                            self.taken[c] = true;
                            return Ok(());
                        }
                        if let Some(l) = self.includes.top() {
                            l.skipping = true;
                        }
                        continue;
                    }
                }
                _ => {}
            }
            self.rest_of_line(system)?;
        }
    }

    fn control_line(
        &mut self,
        system: &mut System,
        hash: &Token,
        at: &Token,
        word: &[u8],
    ) -> Result<Option<Token>, Error> {
        match word {
            b"define" => self.define(system)?,
            b"undef" => self.undef(system)?,
            b"include" => self.include(system, at, false)?,
            b"include_next" => self.include(system, at, true)?,
            b"line" => self.line(system, None)?,
            b"error" | b"warning" => self.diagnostic(system, at, word)?,
            b"pragma" => self.pragma(system, at)?,
            b"ident" | b"sccs" => self.ident(system)?,
            _ if self.assembly => {
                if let Some(l) = self.includes.top() {
                    l.directive = false;
                }
                let n = if at.length <= WORD { at.length } else { WORD };
                self.queued_text[..n].copy_from_slice(&self.text[..n]);
                self.queued = Some(*at);
                self.text[0] = b'#';
                return Ok(Some(*hash));
            }
            _ => {
                let _ = hash;
                return Err(Error::at(
                    b"X007",
                    at,
                    &[b"invalid preprocessing directive #", word],
                ));
            }
        }
        Ok(None)
    }

    fn define(&mut self, system: &mut System) -> Result<(), Error> {
        let name = self.raw(system)?;
        if name.kind != Kind::Identifier {
            return Err(Error::at(
                b"X007",
                &name,
                &[b"macro names must be identifiers"],
            ));
        }
        if &self.text[..name.length] == b"defined" {
            return Err(Error::at(
                b"X007",
                &name,
                &[b"\"defined\" cannot be used as a macro name"],
            ));
        }
        let (spelled, length) = self.word(&name);
        let index = self.intern(system, &spelled[..length])?;
        let start = self.macros.begin(system)?;
        let mut d = Definition::new();
        d.file = name.file;
        d.line = name.line;
        d.column = name.column;
        d.offset = name.offset;
        let mut parameters = [NO_NAME; ARGUMENTS];
        let mut t = self.raw(system)?;
        if is(&self.text, &t, b"(") && !t.space {
            d.function_like = true;
            match self.parameter_list(system, &mut d, &mut parameters) {
                Ok(()) => {}
                Err(e) => {
                    self.macros.abandon(start);
                    return Err(e);
                }
            }
            t = self.raw(system)?;
        }
        match self.replacement_list(system, t, &d, &parameters) {
            Ok(()) => self.macros.define(system, index, start, d),
            Err(e) => {
                self.macros.abandon(start);
                Err(e)
            }
        }
    }

    fn parameter_list(
        &mut self,
        system: &mut System,
        d: &mut Definition,
        parameters: &mut [u32; ARGUMENTS],
    ) -> Result<(), Error> {
        let mut t = self.raw(system)?;
        if is(&self.text, &t, b")") {
            return Ok(());
        }
        loop {
            if d.parameters + 1 >= ARGUMENTS {
                return Err(Error::at(b"R010", &t, &[b"too many macro parameters"]));
            }
            if t.kind == Kind::Identifier {
                let (spelled, length) = self.word(&t);
                let name = self.intern(system, &spelled[..length])?;
                parameters[d.parameters] = name;
                d.parameters += 1;
                t = self.raw(system)?;
                if is(&self.text, &t, b"...") {
                    d.variadic = true;
                    t = self.raw(system)?;
                }
            } else if is(&self.text, &t, b"...") {
                parameters[d.parameters] = self.intern(system, b"__VA_ARGS__")?;
                d.parameters += 1;
                d.variadic = true;
                t = self.raw(system)?;
            } else {
                return Err(Error::at(b"X007", &t, &[b"expected parameter name"]));
            }
            if is(&self.text, &t, b")") {
                return Ok(());
            }
            if d.variadic || !is(&self.text, &t, b",") {
                return Err(Error::at(
                    b"X007",
                    &t,
                    &[b"expected ',' or ')' in macro parameter list"],
                ));
            }
            t = self.raw(system)?;
        }
    }

    fn replacement_list(
        &mut self,
        system: &mut System,
        first: Token,
        d: &Definition,
        parameters: &[u32; ARGUMENTS],
    ) -> Result<(), Error> {
        let mut t = first;
        let mut k = 0;
        let mut after_hash = false;
        let mut last_paste = false;
        while t.kind != Kind::Line && t.kind != Kind::End {
            let mut param = 0u8;
            if t.kind == Kind::Identifier && d.function_like {
                let (spelled, length) = self.word(&t);
                let n = self.lookup(system, &spelled[..length])?;
                let mut i = 0;
                while i < d.parameters {
                    if parameters[i] == n {
                        param = (i + 1) as u8;
                    }
                    i += 1;
                }
            }
            if after_hash && param == 0 {
                return Err(Error::at(
                    b"X007",
                    &t,
                    &[b"'#' is not followed by a macro parameter"],
                ));
            }
            let paste = is(&self.text, &t, b"##");
            if paste && k == 0 {
                return Err(Error::at(
                    b"X007",
                    &t,
                    &[b"'##' cannot appear at either end of a macro expansion"],
                ));
            }
            let mut h = [0u8; TOKEN_HEADER];
            h[0] = match t.kind {
                Kind::Character => 0,
                Kind::Identifier => 2,
                Kind::Number => 5,
                Kind::Punctuator => 8,
                Kind::StringLiteral => 9,
                _ => 6,
            };
            h[1] = (t.space && k > 0) as u8;
            h[2] = param;
            Field::put32(&mut h, 3, t.length as u32);
            self.macros.bodies.add(system, &h)?;
            self.macros.bodies.add(system, &self.text[..t.length])?;
            after_hash = d.function_like && is(&self.text, &t, b"#");
            last_paste = paste;
            k += 1;
            t = self.raw(system)?;
        }
        if last_paste {
            return Err(Error::at(
                b"X007",
                &t,
                &[b"'##' cannot appear at either end of a macro expansion"],
            ));
        }
        if after_hash {
            return Err(Error::at(
                b"X007",
                &t,
                &[b"'#' is not followed by a macro parameter"],
            ));
        }
        Ok(())
    }

    fn undef(&mut self, system: &mut System) -> Result<(), Error> {
        let name = self.raw(system)?;
        if name.kind != Kind::Identifier {
            return Err(Error::at(
                b"X007",
                &name,
                &[b"macro names must be identifiers"],
            ));
        }
        let (spelled, length) = self.word(&name);
        let n = self.lookup(system, &spelled[..length])?;
        if n != NO_NAME {
            self.macros.undefine(system, n)?;
        }
        self.new_line(system)
    }

    fn expanded_line(
        &mut self,
        system: &mut System,
        out: &mut [u8; PATH],
    ) -> Result<(usize, Token), Error> {
        let mut n = 0;
        let mut first = Token::new(Kind::Line);
        let mut k = 0;
        loop {
            let t = self.next(system)?;
            if t.kind == Kind::Line || t.kind == Kind::End {
                return Ok((n, first));
            }
            if k == 0 {
                first = t;
            }
            if n + t.length + 1 > PATH {
                return Err(Error::at(b"R010", &t, &[b"directive line is too long"]));
            }
            if k > 0 && t.space {
                out[n] = b' ';
                n += 1;
            }
            out[n..n + t.length].copy_from_slice(&self.text[..t.length]);
            n += t.length;
            k += 1;
        }
    }

    fn include(&mut self, system: &mut System, at: &Token, next: bool) -> Result<(), Error> {
        let mut line = [0u8; PATH];
        let raw_first = self.raw(system)?;
        let (n, first) = if raw_first.kind == Kind::StringLiteral
            && raw_first.length >= 2
            && raw_first.length <= PATH
            && self.text[0] == b'"'
            && self.text[raw_first.length - 1] == b'"'
        {
            let len = raw_first.length;
            line[..len].copy_from_slice(&self.text[..len]);
            self.new_line(system)?;
            (len, raw_first)
        } else if raw_first.kind == Kind::Punctuator
            && raw_first.length == 1
            && self.text[0] == b'<'
        {
            line[0] = b'<';
            let mut pos = 1usize;
            let mut k = 0usize;
            loop {
                let t = self.raw(system)?;
                if t.kind == Kind::Line || t.kind == Kind::End {
                    break;
                }
                if pos + t.length + 1 > PATH {
                    return Err(Error::at(b"R010", &t, &[b"directive line is too long"]));
                }
                if k > 0 && t.space {
                    line[pos] = b' ';
                    pos += 1;
                }
                line[pos..pos + t.length].copy_from_slice(&self.text[..t.length]);
                pos += t.length;
                k += 1;
                if t.kind == Kind::Punctuator && t.length == 1 && self.text[0] == b'>' {
                    self.new_line(system)?;
                    break;
                }
            }
            (pos, raw_first)
        } else if raw_first.kind == Kind::Line || raw_first.kind == Kind::End {
            (0, raw_first)
        } else {
            let len = if raw_first.length <= WORD {
                raw_first.length
            } else {
                WORD
            };
            self.queued_text[..len].copy_from_slice(&self.text[..len]);
            self.queued = Some(raw_first);
            self.expanded_line(system, &mut line)?
        };
        let (name_start, name_end, quoted) = if n >= 2
            && line[0] == b'"'
            && line[n - 1] == b'"'
            && first.kind == Kind::StringLiteral
        {
            (1, n - 1, true)
        } else if n >= 2 && line[0] == b'<' && line[n - 1] == b'>' {
            (1, n - 1, false)
        } else {
            return Err(Error::at(
                b"X007",
                at,
                &[b"#include expects \"FILENAME\" or <FILENAME>"],
            ));
        };
        let mut header = [0u8; PATH];
        let h = name_end - name_start;
        header[..h].copy_from_slice(&line[name_start..name_end]);
        let level = self.includes.depth - 1;
        let from = if next && self.includes.found[level] != NOT_FOUND {
            self.includes.found[level] + 1
        } else {
            0
        };
        let mut path = [0u8; PATH];
        let found = self.includes.find(
            system,
            &mut self.names,
            &header[..h],
            quoted && !next,
            from,
            &mut path,
        )?;
        let (length, folder) = match found {
            Some(f) => f,
            None => {
                return Err(Error::at(
                    b"X007",
                    at,
                    &[&header[..h], b": no such file in the include path"],
                ));
            }
        };
        let file = self.intern(system, &path[..length])? + 1;
        if self.includes.is_once(system, file - 1)? {
            return Ok(());
        }
        let ok = self.includes.enter(
            system,
            &path[..length],
            file,
            folder,
            self.conditions,
            self.pages,
        )?;
        if !ok {
            return Err(Error::at(b"X007", at, &[&header[..h], b": cannot be read"]));
        }
        self.origins.include(system, &mut self.names, file, at)?;
        Ok(())
    }

    fn line(&mut self, system: &mut System, given: Option<Token>) -> Result<(), Error> {
        let number = match given {
            Some(t) => t,
            None => self.next(system)?,
        };
        let value = if number.kind == Kind::Number {
            crate::lex::literal::Literal::integer(&self.text[..number.length])
        } else {
            None
        };
        let v = match value {
            Some(i) if i.radix == 10 && !i.unsigned && i.longs == 0 && i.value <= 2147483647 => {
                i.value
            }
            _ => {
                return Err(Error::at(
                    b"X007",
                    &number,
                    &[b"#line directive requires a simple digit sequence"],
                ));
            }
        };
        let name = self.next(system)?;
        let mut file = 0u32;
        if name.kind == Kind::StringLiteral {
            let n = name.length;
            let mut spelled = [0u8; PATH];
            if n >= 2 && n - 2 < PATH {
                spelled[..n - 2].copy_from_slice(&self.text[1..n - 1]);
                file = self.intern(system, &spelled[..n - 2])? + 1;
            }
            self.rest_of_line(system)?;
        } else if name.kind != Kind::Line && name.kind != Kind::End {
            return Err(Error::at(b"X007", &name, &[b"invalid filename in #line"]));
        }
        if let Some(l) = self.includes.top() {
            l.source.line_shift = v as i64 - l.source.line as i64;
            if file > 0 {
                l.source.file = file;
            }
        }
        if file > 0 {
            self.origins.file(system, &mut self.names, file)?;
        }
        Ok(())
    }

    fn diagnostic(&mut self, system: &mut System, at: &Token, word: &[u8]) -> Result<(), Error> {
        let mut message = [0u8; 200];
        let mut n = 0;
        let mut k = 0;
        loop {
            let t = self.raw(system)?;
            if t.kind == Kind::Line || t.kind == Kind::End {
                break;
            }
            if k > 0 && t.space && n < message.len() {
                message[n] = b' ';
                n += 1;
            }
            let mut i = 0;
            while i < t.length && n < message.len() {
                message[n] = self.text[i];
                n += 1;
                i += 1;
            }
            k += 1;
        }
        if word == b"error" {
            return Err(Error::at(b"X007", at, &[b"#error ", &message[..n]]));
        }
        Ok(())
    }

    fn ident(&mut self, system: &mut System) -> Result<(), Error> {
        self.rest_of_line(system)
    }

    fn pragma(&mut self, system: &mut System, at: &Token) -> Result<(), Error> {
        let first = self.raw(system)?;
        if first.kind == Kind::Line || first.kind == Kind::End {
            return Ok(());
        }
        let (word, n) = self.word(&first);
        if first.kind == Kind::Identifier {
            if &word[..n] == b"once" {
                let file = self.includes.files[self.includes.depth - 1];
                if file > 0 {
                    self.includes.set_once(system, file - 1)?;
                }
                return self.rest_of_line(system);
            }
            if &word[..n] == b"pack" {
                let mut line = [0u8; PATH];
                let (len, _) = self.expanded_line(system, &mut line)?;
                return self.pragma_pack(system, &line[..len], at);
            }
            if &word[..n] == b"STDC" {
                let k = self.raw(system)?;
                if k.kind == Kind::Line || k.kind == Kind::End {
                    return Ok(());
                }
                let (kw, kl) = self.word(&k);
                let v = self.raw(system)?;
                if v.kind == Kind::Line || v.kind == Kind::End {
                    return Ok(());
                }
                let (vw, vl) = self.word(&v);
                if k.kind == Kind::Identifier && v.kind == Kind::Identifier {
                    self.pragma_stdc(&kw[..kl], &vw[..vl]);
                }
                return self.rest_of_line(system);
            }
        }
        self.rest_of_line(system)
    }

    fn pragma_stdc(&mut self, kind: &[u8], state: &[u8]) {
        let val = match state {
            b"DEFAULT" => 0u8,
            b"OFF" => 1u8,
            b"ON" => 2u8,
            _ => return,
        };
        match kind {
            b"FENV_ACCESS" => self.fenv_access = val,
            b"FP_CONTRACT" => self.fp_contract = val,
            b"CX_LIMITED_RANGE" => self.cx_limited_range = val,
            _ => {}
        }
    }

    fn pragma_pack(&mut self, system: &mut System, rest: &[u8], at: &Token) -> Result<(), Error> {
        let mut lexer = Lexer::new(Source::memory(rest, at.file)?);
        let mut buf = [0u8; TEXT];
        let open = lexer.token(system, &mut buf)?;
        if !is(&buf, &open, b"(") {
            return Err(Error::at(b"X007", at, &[b"malformed #pragma pack"]));
        }
        let t = lexer.token(system, &mut buf)?;
        if is(&buf, &t, b")") {
            self.pack = 0;
            return Ok(());
        }
        if t.kind == Kind::Number {
            let align = parse_pack_align(&buf[..t.length], at)?;
            let close = lexer.token(system, &mut buf)?;
            if !is(&buf, &close, b")") {
                return Err(Error::at(b"X007", at, &[b"malformed #pragma pack"]));
            }
            self.pack = align;
            return Ok(());
        }
        if t.kind != Kind::Identifier {
            return Err(Error::at(b"X007", at, &[b"malformed #pragma pack"]));
        }
        let mut cmd = [0u8; WORD];
        let cl = if t.length <= WORD { t.length } else { WORD };
        cmd[..cl].copy_from_slice(&buf[..cl]);
        if &cmd[..cl] == b"show" {
            let close = lexer.token(system, &mut buf)?;
            if !is(&buf, &close, b")") {
                return Err(Error::at(b"X007", at, &[b"malformed #pragma pack"]));
            }
            return Ok(());
        }
        let push = &cmd[..cl] == b"push";
        let pop = &cmd[..cl] == b"pop";
        if !push && !pop {
            return Err(Error::at(b"X007", at, &[b"malformed #pragma pack"]));
        }
        let mut id = NO_NAME;
        let mut align: Option<u32> = None;
        loop {
            let u = lexer.token(system, &mut buf)?;
            if is(&buf, &u, b")") {
                break;
            }
            if !is(&buf, &u, b",") {
                return Err(Error::at(b"X007", at, &[b"malformed #pragma pack"]));
            }
            let v = lexer.token(system, &mut buf)?;
            if v.kind == Kind::Number {
                align = Some(parse_pack_align(&buf[..v.length], at)?);
            } else if v.kind == Kind::Identifier {
                let vl = if v.length <= WORD { v.length } else { WORD };
                let mut name = [0u8; WORD];
                name[..vl].copy_from_slice(&buf[..vl]);
                id = self.intern(system, &name[..vl])?;
            } else {
                return Err(Error::at(b"X007", at, &[b"malformed #pragma pack"]));
            }
        }
        if push {
            if self.pack_depth == PACK_STACK {
                return Err(Error::at(
                    b"R010",
                    at,
                    &[b"#pragma pack stack nested too deeply"],
                ));
            }
            self.pack_aligns[self.pack_depth] = self.pack;
            self.pack_ids[self.pack_depth] = id;
            self.pack_depth += 1;
            if let Some(a) = align {
                self.pack = a;
            }
        } else {
            if id != NO_NAME {
                let mut k = self.pack_depth;
                while k > 0 {
                    k -= 1;
                    if self.pack_ids[k] == id {
                        self.pack = self.pack_aligns[k];
                        self.pack_depth = k;
                        break;
                    }
                }
            } else if self.pack_depth > 0 {
                self.pack_depth -= 1;
                self.pack = self.pack_aligns[self.pack_depth];
            }
            if let Some(a) = align {
                self.pack = a;
            }
        }
        Ok(())
    }

    pub fn finish(&mut self, system: &mut System) {
        self.includes.finish(system);
        self.macros.finish(system);
        self.expander.finish(system);
        self.names.finish(system);
    }
}

fn put(line: &mut [u8], length: &mut usize, bytes: &[u8]) -> bool {
    if *length + bytes.len() > line.len() {
        return false;
    }
    line[*length..*length + bytes.len()].copy_from_slice(bytes);
    *length += bytes.len();
    true
}

fn parse_pack_align(text: &[u8], at: &Token) -> Result<u32, Error> {
    match crate::lex::literal::Literal::integer(text) {
        Some(i) if i.value == 0 => Ok(0),
        Some(i) if i.value <= 4096 && (i.value & (i.value - 1)) == 0 => Ok(i.value as u32),
        _ => Err(Error::at(
            b"X007",
            at,
            &[b"#pragma pack alignment must be a power of two"],
        )),
    }
}
