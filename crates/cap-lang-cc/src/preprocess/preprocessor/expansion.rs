// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::text::name::Name;
use cap_common::text::number::decimal;
use cap_common::text::words::copy;

use crate::error::Error;
use crate::lex::kind::Kind;
use crate::lex::lexer::Lexer;
use crate::lex::source::{MEMORY, Source};
use crate::lex::token::{TEXT, Token, WORD};
use crate::preprocess::builtin::Builtin;
use crate::preprocess::definition::{Definition, TOKEN_HEADER};
use crate::preprocess::expander::{Expander, Frame, HEADER, NO_MACRO};
use crate::preprocess::includes::PATH;

use super::{ARGUMENTS, Preprocessor, is};

impl Preprocessor {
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

    fn body_is_paste(&mut self, system: &mut System, at: u64) -> Result<bool, Error> {
        let mut h = [0u8; TOKEN_HEADER + 2];
        self.macros.bodies.copy(system, at, &mut h)?;
        Ok(h[0] == 8
            && h[3] == 2
            && h[4] == 0
            && h[TOKEN_HEADER] == b'#'
            && h[TOKEN_HEADER + 1] == b'#')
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

    pub(super) fn builtin(&mut self, system: &mut System, b: Builtin, site: &Token) -> Result<(), Error> {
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

    pub(super) fn expand(&mut self, system: &mut System, d: &Definition, site: &Token) -> Result<(), Error> {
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

    fn is_comma(&mut self, system: &mut System, at: u64) -> Result<bool, Error> {
        let t = Expander::head(system, &mut self.expander.tokens, at)?;
        if t.kind != Kind::Punctuator || t.length != 1 {
            return Ok(false);
        }
        Ok(self.expander.tokens.get(system, at + HEADER as u64)? == b',')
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
}

fn put(line: &mut [u8], length: &mut usize, bytes: &[u8]) -> bool {
    if *length + bytes.len() > line.len() {
        return false;
    }
    line[*length..*length + bytes.len()].copy_from_slice(bytes);
    *length += bytes.len();
    true
}
