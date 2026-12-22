// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::commands::Commands;
use cap_common::text::number::decimal;

pub const SIZE: usize = 1 << 20;
pub const SECTIONS: usize = 512;
const REGIONS: usize = 16;
const MARKS: usize = 32;
const NAMES: usize = 16384;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Unsupported {
    pub feature: &'static [u8],
    pub line: u32,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    Punctuation,
    End,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Token {
    kind: Kind,
    start: usize,
    end: usize,
    line: u32,
}

#[derive(Clone, Copy)]
struct Region {
    name: (usize, usize),
    origin: (usize, usize),
    used: bool,
}

impl Region {
    const EMPTY: Region = Region {
        name: (0, 0),
        origin: (0, 0),
        used: false,
    };
}

pub struct Script {
    text: [u8; SIZE],
    length: usize,
    at: usize,
    line: u32,
    peeked: Option<Token>,
    names: [u8; NAMES],
    names_used: usize,
    order: [(usize, usize, i32); SECTIONS],
    order_count: usize,
    last_out: Option<(usize, usize)>,
    regions: [Region; REGIONS],
    region_count: usize,
    pending_start: Option<(usize, usize)>,
    pending_align: Option<(usize, usize)>,
    marks: [(usize, usize); MARKS],
    mark_count: usize,
}

fn is_word_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric()
        || c == b'_'
        || c == b'.'
        || c == b'$'
        || c == b'*'
        || c == b'?'
        || c == b'-'
        || c == b'['
        || c == b']'
        || c == b'/'
        || c == b'~'
}

impl Script {
    pub fn new() -> Script {
        Script {
            text: [0; SIZE],
            length: 0,
            at: 0,
            line: 1,
            peeked: None,
            names: [0; NAMES],
            names_used: 0,
            order: [(0, 0, -1); SECTIONS],
            order_count: 0,
            last_out: None,
            regions: [Region::EMPTY; REGIONS],
            region_count: 0,
            pending_start: None,
            pending_align: None,
            marks: [(0, 0); MARKS],
            mark_count: 0,
        }
    }

    pub fn buffer(&mut self) -> &mut [u8; SIZE] {
        &mut self.text
    }

    pub fn set_length(&mut self, length: usize) {
        self.length = if length > SIZE { SIZE } else { length };
    }

    pub fn slice(&self, start: usize, end: usize) -> &[u8] {
        &self.text[start..end]
    }

    fn save_name(&mut self, s: &[u8]) -> (usize, usize) {
        let start = self.names_used;
        let len = if start + s.len() <= NAMES {
            s.len()
        } else {
            NAMES - start
        };
        self.names[start..start + len].copy_from_slice(&s[..len]);
        self.names_used += len;
        (start, start + len)
    }

    fn save_text_name(&mut self, s: usize, e: usize) -> (usize, usize) {
        let start = self.names_used;
        let len = if start + (e - s) <= NAMES {
            e - s
        } else {
            NAMES - start
        };
        self.names[start..start + len].copy_from_slice(&self.text[s..s + len]);
        self.names_used += len;
        (start, start + len)
    }

    fn save_sub_name(&mut self, base: &[u8], idx: u32) -> (usize, usize) {
        let mut buf = [0u8; 256];
        let bl = base.len().min(240);
        buf[..bl].copy_from_slice(&base[..bl]);
        buf[bl] = b'.';
        let dl = decimal(idx as u64, &mut buf[bl + 1..]);
        self.save_name(&buf[..bl + 1 + dl])
    }

    fn token(&mut self) -> Token {
        if let Some(t) = self.peeked {
            self.peeked = None;
            return t;
        }
        loop {
            while self.at < self.length && self.text[self.at].is_ascii_whitespace() {
                if self.text[self.at] == b'\n' {
                    self.line += 1;
                }
                self.at += 1;
            }
            if self.at + 1 < self.length
                && self.text[self.at] == b'/'
                && self.text[self.at + 1] == b'*'
            {
                self.at += 2;
                while self.at + 1 < self.length
                    && !(self.text[self.at] == b'*' && self.text[self.at + 1] == b'/')
                {
                    if self.text[self.at] == b'\n' {
                        self.line += 1;
                    }
                    self.at += 1;
                }
                if self.at + 1 < self.length {
                    self.at += 2;
                }
                continue;
            }
            break;
        }
        if self.at >= self.length {
            return Token {
                kind: Kind::End,
                start: self.length,
                end: self.length,
                line: self.line,
            };
        }
        let start = self.at;
        let c = self.text[self.at];
        if c == b'"' {
            let line = self.line;
            self.at += 1;
            let inner = self.at;
            while self.at < self.length && self.text[self.at] != b'"' {
                if self.text[self.at] == b'\n' {
                    self.line += 1;
                }
                self.at += 1;
            }
            let end = self.at;
            if self.at < self.length {
                self.at += 1;
            }
            return Token {
                kind: Kind::Word,
                start: inner,
                end,
                line,
            };
        }
        if is_word_byte(c) && !(c == b'/' && !self.discard_at(start)) {
            if c == b'/' {
                self.at += 9;
            } else {
                while self.at < self.length
                    && is_word_byte(self.text[self.at])
                    && self.text[self.at] != b'/'
                {
                    self.at += 1;
                }
            }
            return Token {
                kind: Kind::Word,
                start,
                end: self.at,
                line: self.line,
            };
        }
        self.at += 1;
        Token {
            kind: Kind::Punctuation,
            start,
            end: self.at,
            line: self.line,
        }
    }

    fn discard_at(&self, at: usize) -> bool {
        at + 9 <= self.length && &self.text[at..at + 9] == b"/DISCARD/"
    }

    fn peek(&mut self) -> Token {
        let t = self.token();
        self.peeked = Some(t);
        t
    }

    fn is(&self, t: &Token, s: &[u8]) -> bool {
        &self.text[t.start..t.end] == s
    }

    fn unsupported(&self, feature: &'static [u8], t: &Token) -> Unsupported {
        Unsupported {
            feature,
            line: t.line,
            start: t.start,
            end: t.end,
        }
    }

    fn expect(&mut self, s: &[u8]) -> Result<Token, Unsupported> {
        let t = self.token();
        if !self.is(&t, s) {
            return Err(self.unsupported(b"syntax this reader does not know", &t));
        }
        Ok(t)
    }

    fn skip_parens(&mut self) -> Result<(), Unsupported> {
        self.expect(b"(")?;
        let mut depth = 1u32;
        while depth > 0 {
            let u = self.token();
            if u.kind == Kind::End {
                return Err(self.unsupported(b"an unclosed parenthesis", &u));
            }
            if self.is(&u, b"(") {
                depth += 1;
            } else if self.is(&u, b")") {
                depth -= 1;
            }
        }
        Ok(())
    }

    pub fn script(&mut self, c: &mut Commands) -> Result<(), Unsupported> {
        loop {
            let t = self.peek();
            if t.kind == Kind::End {
                break;
            }
            self.statement(c)?;
        }
        if self.mark_count > 0
            && let Some((ls, le)) = self.last_out
        {
            let mut m = 0;
            while m < self.mark_count {
                let (ms, me) = self.marks[m];
                c.arg(b"--define");
                c.arg_joined(&[&self.text[ms..me], b"=__stop_", &self.names[ls..le]]);
                m += 1;
            }
            self.mark_count = 0;
        }
        if self.order_count > 0 {
            let mut joined = [0u8; 32768];
            let mut n = 0;
            let mut emitted = 0usize;
            let max_pass = self.region_count as i32;
            let mut p_idx = 0i32;
            while p_idx <= max_pass {
                let pass = if p_idx < max_pass { p_idx } else { -1 };
                let mut last_in_pass = usize::MAX;
                if pass == 0 {
                    let mut j = 0;
                    while j < self.order_count {
                        if self.order[j].2 == 0 {
                            last_in_pass = j;
                        }
                        j += 1;
                    }
                }
                let mut k = 0;
                while k < self.order_count {
                    let (s, e, r) = self.order[k];
                    if r == pass {
                        if pass == 0 && k == last_in_pass {
                            let synth: [&[u8]; 2] = [b".got", b"__cap_relocs"];
                            let mut si = 0;
                            while si < synth.len() {
                                let sn = synth[si];
                                if n + 1 + sn.len() <= joined.len() {
                                    if emitted > 0 {
                                        joined[n] = b',';
                                        n += 1;
                                    }
                                    joined[n..n + sn.len()].copy_from_slice(sn);
                                    n += sn.len();
                                    emitted += 1;
                                }
                                si += 1;
                            }
                        }
                        if n + 1 + (e - s) > joined.len() {
                            break;
                        }
                        if emitted > 0 {
                            joined[n] = b',';
                            n += 1;
                        }
                        joined[n..n + (e - s)].copy_from_slice(&self.names[s..e]);
                        n += e - s;
                        emitted += 1;
                    }
                    k += 1;
                }
                p_idx += 1;
            }
            c.arg(b"--order");
            c.arg(&joined[..n]);
        }
        Ok(())
    }

    fn memory(&mut self) -> Result<(), Unsupported> {
        self.expect(b"{")?;
        loop {
            let t = self.token();
            if t.kind == Kind::End {
                return Err(self.unsupported(b"an unclosed MEMORY", &t));
            }
            if self.is(&t, b"}") {
                return Ok(());
            }
            if self.is(&t, b";") {
                continue;
            }
            let rname = (t.start, t.end);
            let mut u = self.peek();
            if self.is(&u, b"(") {
                self.skip_parens()?;
                u = self.peek();
            }
            if !self.is(&u, b":") {
                return Err(self.unsupported(b"syntax this reader does not know", &u));
            }
            self.token();
            let mut origin = (0usize, 0usize);
            loop {
                let k = self.token();
                if k.kind == Kind::End {
                    return Err(self.unsupported(b"an unclosed MEMORY", &k));
                }
                if self.is(&k, b"ORIGIN") || self.is(&k, b"org") || self.is(&k, b"o") {
                    self.expect(b"=")?;
                    let v = self.token();
                    if is_number(&self.text[v.start..v.end]) {
                        origin = (v.start, v.end);
                    } else if self.is(&v, b"(") {
                        let mut depth = 1u32;
                        while depth > 0 {
                            let x = self.token();
                            if x.kind == Kind::End {
                                return Err(self.unsupported(b"an unclosed parenthesis", &x));
                            }
                            if self.is(&x, b"(") {
                                depth += 1;
                            } else if self.is(&x, b")") {
                                depth -= 1;
                            }
                        }
                    }
                } else if self.is(&k, b"LENGTH") || self.is(&k, b"len") || self.is(&k, b"l") {
                    self.expect(b"=")?;
                    let mut depth = 0u32;
                    loop {
                        let p = self.peek();
                        if p.kind == Kind::End {
                            break;
                        }
                        if depth == 0
                            && (self.is(&p, b"}") || self.is(&p, b",") || self.is(&p, b";"))
                        {
                            break;
                        }
                        if depth == 0 && p.line > k.line && p.kind == Kind::Word {
                            break;
                        }
                        let x = self.token();
                        if self.is(&x, b"(") {
                            depth += 1;
                        } else if self.is(&x, b")") {
                            depth = depth.saturating_sub(1);
                        }
                    }
                }
                let sep = self.peek();
                if self.is(&sep, b",") {
                    self.token();
                    continue;
                }
                break;
            }
            if origin.1 > origin.0 && self.region_count < REGIONS {
                self.regions[self.region_count] = Region {
                    name: rname,
                    origin,
                    used: false,
                };
                self.region_count += 1;
            }
        }
    }

    fn find_region(&self, name: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.region_count {
            let (s, e) = self.regions[i].name;
            if &self.text[s..e] == name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn statement(&mut self, c: &mut Commands) -> Result<(), Unsupported> {
        let t = self.token();
        if t.kind == Kind::Punctuation && self.is(&t, b";") {
            return Ok(());
        }
        if t.kind != Kind::Word {
            return Err(self.unsupported(b"syntax this reader does not know", &t));
        }
        if self.is(&t, b"OUTPUT_ARCH") || self.is(&t, b"OUTPUT_FORMAT") || self.is(&t, b"ASSERT") {
            return self.skip_parens();
        }
        if self.is(&t, b"MEMORY") {
            return self.memory();
        }
        if self.is(&t, b"ENTRY") {
            self.expect(b"(")?;
            let name = self.token();
            self.expect(b")")?;
            c.arg(b"--entry");
            c.arg(&self.text[name.start..name.end]);
            return Ok(());
        }
        if self.is(&t, b"PROVIDE") || self.is(&t, b"PROVIDE_HIDDEN") || self.is(&t, b"HIDDEN") {
            return self.wrapped_assignment(c, false, None);
        }
        if self.is(&t, b"SECTIONS") {
            self.expect(b"{")?;
            loop {
                let u = self.peek();
                if u.kind == Kind::End {
                    return Err(self.unsupported(b"an unclosed SECTIONS", &u));
                }
                if self.is(&u, b"}") {
                    self.token();
                    return Ok(());
                }
                self.sections_command(c)?;
            }
        }
        let next = self.peek();
        if self.is(&next, b"=") {
            return self.assignment(c, t, false, None);
        }
        Err(self.unsupported(feature_name(&self.text[t.start..t.end]), &t))
    }

    fn wrapped_assignment(
        &mut self,
        c: &mut Commands,
        inside: bool,
        cur_out: Option<(usize, usize)>,
    ) -> Result<(), Unsupported> {
        self.expect(b"(")?;
        let name = self.token();
        self.expect(b"=")?;
        let v = self.token();
        let after = self.peek();
        if self.is(&after, b")") {
            self.token();
            let semi = self.peek();
            if self.is(&semi, b";") {
                self.token();
            }
            if self.is(&v, b".") {
                if let Some((os, oe)) = cur_out {
                    c.arg(b"--define");
                    c.arg_joined(&[
                        &self.text[name.start..name.end],
                        b"=__start_",
                        &self.names[os..oe],
                    ]);
                } else if self.mark_count < MARKS {
                    self.marks[self.mark_count] = (name.start, name.end);
                    self.mark_count += 1;
                }
                return Ok(());
            }
            c.arg(b"--define");
            c.arg_joined(&[
                &self.text[name.start..name.end],
                b"=",
                &self.text[v.start..v.end],
            ]);
            return Ok(());
        }
        if (self.is(&v, b"LOADADDR") || self.is(&v, b"ADDR")) && self.is(&after, b"(") {
            self.token();
            let sec = self.token();
            self.expect(b")")?;
            self.expect(b")")?;
            let semi = self.peek();
            if self.is(&semi, b";") {
                self.token();
            }
            c.arg(b"--define");
            c.arg_joined(&[
                &self.text[name.start..name.end],
                b"=__start_",
                &self.text[sec.start..sec.end],
            ]);
            return Ok(());
        }
        if self.is(&v, b"SIZEOF") && self.is(&after, b"(") {
            self.token();
            let sec = self.token();
            self.expect(b")")?;
            self.expect(b")")?;
            let semi = self.peek();
            if self.is(&semi, b";") {
                self.token();
            }
            c.arg(b"--define");
            c.arg_joined(&[
                &self.text[name.start..name.end],
                b"=__stop_",
                &self.text[sec.start..sec.end],
                b"-__start_",
                &self.text[sec.start..sec.end],
            ]);
            return Ok(());
        }
        let mut op = None;
        let mut rhs = Token {
            kind: Kind::End,
            start: 0,
            end: 0,
            line: v.line,
        };
        if self.is(&after, b"+") || self.is(&after, b"-") {
            op = Some(self.token());
            rhs = self.token();
        }
        let mut depth = 1u32;
        while depth > 0 {
            let u = self.token();
            if u.kind == Kind::End {
                return Err(self.unsupported(b"an unclosed parenthesis", &u));
            }
            if self.is(&u, b"(") {
                depth += 1;
            } else if self.is(&u, b")") {
                depth -= 1;
            }
        }
        let semi = self.peek();
        if self.is(&semi, b";") {
            self.token();
        }
        if self.is(&name, b"__global_pointer$") {
            return Ok(());
        }
        if let Some(op_t) = op
            && rhs.kind == Kind::Word
        {
            if self.is(&v, b".") {
                if let Some((os, oe)) = cur_out {
                    c.arg(b"--define");
                    c.arg_joined(&[
                        &self.text[name.start..name.end],
                        b"=__start_",
                        &self.names[os..oe],
                        &self.text[op_t.start..op_t.end],
                        &self.text[rhs.start..rhs.end],
                    ]);
                }
            } else if !inside {
                c.arg(b"--define");
                c.arg_joined(&[
                    &self.text[name.start..name.end],
                    b"=",
                    &self.text[v.start..v.end],
                    &self.text[op_t.start..op_t.end],
                    &self.text[rhs.start..rhs.end],
                ]);
            }
        }
        Ok(())
    }

    fn sections_command(&mut self, c: &mut Commands) -> Result<(), Unsupported> {
        let t = self.token();
        if self.is(&t, b";") {
            return Ok(());
        }
        if t.kind != Kind::Word {
            return Err(self.unsupported(b"syntax this reader does not know", &t));
        }
        if self.is(&t, b"ASSERT") {
            self.skip_parens()?;
            let semi = self.peek();
            if self.is(&semi, b";") {
                self.token();
            }
            return Ok(());
        }
        if self.is(&t, b"PROVIDE") || self.is(&t, b"PROVIDE_HIDDEN") || self.is(&t, b"HIDDEN") {
            return self.wrapped_assignment(c, false, None);
        }
        let next = self.peek();
        if self.is(&next, b"=") {
            return self.assignment(c, t, false, None);
        }
        if self.is(&t, b"/DISCARD/") {
            return self.discard(c);
        }
        if self.is(&t, b"INCLUDE") || self.is(&t, b"OVERLAY") {
            return Err(self.unsupported(feature_name(&self.text[t.start..t.end]), &t));
        }
        self.output_section(c, t)
    }

    fn assignment(
        &mut self,
        c: &mut Commands,
        name: Token,
        inside: bool,
        cur_out: Option<(usize, usize)>,
    ) -> Result<(), Unsupported> {
        self.expect(b"=")?;
        let v = self.token();
        let mut end = self.token();
        let mut align: Option<Token> = None;
        if self.is(&v, b"ALIGN") && self.is(&end, b"(") {
            let n = self.token();
            self.expect(b")")?;
            align = Some(n);
            end = self.token();
        } else if (self.is(&v, b"LOADADDR") || self.is(&v, b"ADDR")) && self.is(&end, b"(") {
            let sec = self.token();
            self.expect(b")")?;
            end = self.token();
            if !self.is(&end, b";") {
                return Err(self.unsupported(b"syntax this reader does not know", &end));
            }
            c.arg(b"--define");
            c.arg_joined(&[
                &self.text[name.start..name.end],
                b"=__start_",
                &self.text[sec.start..sec.end],
            ]);
            return Ok(());
        } else if self.is(&v, b"SIZEOF") && self.is(&end, b"(") {
            let sec = self.token();
            self.expect(b")")?;
            end = self.token();
            if !self.is(&end, b";") {
                return Err(self.unsupported(b"syntax this reader does not know", &end));
            }
            c.arg(b"--define");
            c.arg_joined(&[
                &self.text[name.start..name.end],
                b"=__stop_",
                &self.text[sec.start..sec.end],
                b"-__start_",
                &self.text[sec.start..sec.end],
            ]);
            return Ok(());
        } else if self.is(&end, b"-") || self.is(&end, b"+") {
            let op = end;
            let rhs = self.token();
            let semi = self.token();
            if !self.is(&semi, b";") {
                return Err(
                    self.unsupported(b"an expression (only a number, a symbol or ALIGN(N))", &v)
                );
            }
            if !inside
                && self.mark_count > 0
                && let Some((ls, le)) = self.last_out
            {
                let mut m = 0;
                while m < self.mark_count {
                    let (ms, me) = self.marks[m];
                    c.arg(b"--define");
                    c.arg_joined(&[&self.text[ms..me], b"=__stop_", &self.names[ls..le]]);
                    m += 1;
                }
                self.mark_count = 0;
            }
            c.arg(b"--define");
            c.arg_joined(&[
                &self.text[name.start..name.end],
                b"=",
                &self.text[v.start..v.end],
                &self.text[op.start..op.end],
                &self.text[rhs.start..rhs.end],
            ]);
            return Ok(());
        }
        if !self.is(&end, b";") {
            return Err(
                self.unsupported(b"an expression (only a number, a symbol or ALIGN(N))", &v)
            );
        }
        let dot = self.is(&name, b".");
        if dot {
            if inside {
                if align.is_some() {
                    return Ok(());
                }
                return Err(self.unsupported(b"setting . inside an output section", &name));
            }
            match align {
                Some(n) => {
                    if !is_number(&self.text[n.start..n.end]) {
                        return Err(self.unsupported(b"ALIGN of something not a number", &n));
                    }
                    self.pending_align = Some((n.start, n.end));
                }
                None => {
                    if !is_number(&self.text[v.start..v.end]) {
                        return Err(self.unsupported(b"setting . to something not a number", &v));
                    }
                    if self.mark_count > 0
                        && let Some((ls, le)) = self.last_out
                    {
                        let mut m = 0;
                        while m < self.mark_count {
                            let (ms, me) = self.marks[m];
                            c.arg(b"--define");
                            c.arg_joined(&[&self.text[ms..me], b"=__stop_", &self.names[ls..le]]);
                            m += 1;
                        }
                        self.mark_count = 0;
                    }
                    self.pending_start = Some((v.start, v.end));
                }
            }
            return Ok(());
        }
        if self.is(&v, b".") && align.is_none() {
            if inside {
                if let Some((os, oe)) = cur_out {
                    c.arg(b"--define");
                    c.arg_joined(&[
                        &self.text[name.start..name.end],
                        b"=__stop_",
                        &self.names[os..oe],
                    ]);
                    return Ok(());
                }
                return Err(self.unsupported(b"a symbol at the location counter (sym = .)", &name));
            }
            if self.mark_count == MARKS {
                return Err(self.unsupported(b"more than 32 waiting `sym = .` lines", &name));
            }
            self.marks[self.mark_count] = (name.start, name.end);
            self.mark_count += 1;
            return Ok(());
        }
        if align.is_some() {
            if inside && let Some((os, oe)) = cur_out {
                c.arg(b"--define");
                c.arg_joined(&[
                    &self.text[name.start..name.end],
                    b"=__stop_",
                    &self.names[os..oe],
                ]);
                return Ok(());
            }
            return Err(self.unsupported(b"a symbol at an aligned location counter", &name));
        }
        c.arg(b"--define");
        c.arg_joined(&[
            &self.text[name.start..name.end],
            b"=",
            &self.text[v.start..v.end],
        ]);
        Ok(())
    }

    fn output_section(&mut self, c: &mut Commands, name: Token) -> Result<(), Unsupported> {
        let base_slice = (name.start, name.end);
        let mut cur_out = self.save_text_name(base_slice.0, base_slice.1);
        let mut sub_index = 0u32;
        let mut t = self.token();
        let mut start = self.pending_start;
        let mut align = self.pending_align;
        let mut zero_addr = false;
        self.pending_start = None;
        self.pending_align = None;
        loop {
            if t.kind == Kind::Word && self.is(&t, b"ALIGN") {
                self.expect(b"(")?;
                let n = self.token();
                self.expect(b")")?;
                if !is_number(&self.text[n.start..n.end]) {
                    return Err(self.unsupported(b"ALIGN of something not a number", &n));
                }
                align = Some((n.start, n.end));
                t = self.token();
            } else if self.is(&t, b"(") {
                let _attr = self.token();
                self.expect(b")")?;
                t = self.token();
            } else if t.kind == Kind::Word && is_number(&self.text[t.start..t.end]) {
                if self.is(&t, b"0") {
                    zero_addr = true;
                } else {
                    start = Some((t.start, t.end));
                }
                t = self.token();
            } else {
                break;
            }
        }
        if !self.is(&t, b":") {
            return Err(self.unsupported(b"syntax this reader does not know", &t));
        }
        t = self.token();
        loop {
            if self.is(&t, b"AT") {
                self.expect(b"(")?;
                let a = self.token();
                self.expect(b")")?;
                if !is_number(&self.text[a.start..a.end]) {
                    return Err(self.unsupported(b"AT of something not a number", &a));
                }
                c.arg(b"--load-address");
                c.arg_joined(&[
                    &self.names[cur_out.0..cur_out.1],
                    b"=",
                    &self.text[a.start..a.end],
                ]);
                t = self.token();
            } else if self.is(&t, b"SUBALIGN") {
                self.expect(b"(")?;
                let n = self.token();
                self.expect(b")")?;
                if !is_number(&self.text[n.start..n.end]) {
                    return Err(self.unsupported(b"SUBALIGN of something not a number", &n));
                }
                if align.is_none() {
                    align = Some((n.start, n.end));
                }
                t = self.token();
            } else {
                break;
            }
        }
        if !zero_addr {
            let mut m = 0;
            while m < self.mark_count {
                let (ms, me) = self.marks[m];
                c.arg(b"--define");
                c.arg_joined(&[
                    &self.text[ms..me],
                    b"=__start_",
                    &self.names[cur_out.0..cur_out.1],
                ]);
                m += 1;
            }
            self.mark_count = 0;
        }
        if !self.is(&t, b"{") {
            return Err(self.unsupported(b"output section attributes", &t));
        }
        let first_out = cur_out;
        let mut sub_outs = [cur_out; 16];
        let mut sub_count = 1usize;
        let mut inputs = false;
        let mut end_marks = [(0usize, 0usize); 16];
        let mut end_mark_count = 0usize;
        loop {
            let u = self.token();
            if u.kind == Kind::End {
                return Err(self.unsupported(b"an unclosed output section", &u));
            }
            if self.is(&u, b"}") {
                break;
            }
            if self.is(&u, b";") {
                continue;
            }
            if self.is(&u, b"FILL") || self.is(&u, b"ASSERT") {
                self.skip_parens()?;
                let semi = self.peek();
                if self.is(&semi, b";") {
                    self.token();
                }
                continue;
            }
            if self.is(&u, b"PROVIDE") || self.is(&u, b"PROVIDE_HIDDEN") || self.is(&u, b"HIDDEN") {
                self.wrapped_assignment(c, true, Some(cur_out))?;
                continue;
            }
            let next = self.peek();
            if self.is(&u, b".") && self.is(&next, b"+") {
                loop {
                    let x = self.token();
                    if x.kind == Kind::End || self.is(&x, b";") {
                        break;
                    }
                }
                continue;
            }
            if self.is(&next, b"=") {
                let saved = (self.at, self.line, self.peeked);
                self.expect(b"=")?;
                let v = self.token();
                let after_v = self.token();
                if self.is(&u, b".") && self.is(&v, b"ALIGN") && self.is(&after_v, b"(") {
                    let n = self.token();
                    self.expect(b")")?;
                    self.expect(b";")?;
                    if !inputs && align.is_none() && is_number(&self.text[n.start..n.end]) {
                        align = Some((n.start, n.end));
                    }
                    continue;
                }
                let is_dot = self.is(&v, b".") && self.is(&after_v, b";");
                let is_align_dot = if !is_dot && self.is(&v, b"ALIGN") && self.is(&after_v, b"(") {
                    let _n = self.token();
                    self.expect(b")")?;
                    self.expect(b";")?;
                    true
                } else {
                    false
                };
                if is_dot || is_align_dot {
                    if self.is(&u, b".") {
                        return Err(self.unsupported(b"setting . inside an output section", &u));
                    }
                    if !inputs {
                        c.arg(b"--define");
                        c.arg_joined(&[
                            &self.text[u.start..u.end],
                            b"=__start_",
                            &self.names[cur_out.0..cur_out.1],
                        ]);
                    } else if end_mark_count < end_marks.len() {
                        end_marks[end_mark_count] = (u.start, u.end);
                        end_mark_count += 1;
                    }
                    continue;
                }
                self.at = saved.0;
                self.line = saved.1;
                self.peeked = saved.2;
                self.assignment(c, u, true, Some(cur_out))?;
                continue;
            }
            if end_mark_count > 0 && !zero_addr {
                sub_index += 1;
                let mut bcopy = [0u8; 256];
                let bl = (base_slice.1 - base_slice.0).min(256);
                bcopy[..bl].copy_from_slice(&self.text[base_slice.0..base_slice.0 + bl]);
                cur_out = self.save_sub_name(&bcopy[..bl], sub_index);
                if sub_count < sub_outs.len() {
                    sub_outs[sub_count] = cur_out;
                    sub_count += 1;
                }
                let mut em = 0;
                while em < end_mark_count {
                    let (ms, me) = end_marks[em];
                    c.arg(b"--define");
                    c.arg_joined(&[
                        &self.text[ms..me],
                        b"=__start_",
                        &self.names[cur_out.0..cur_out.1],
                    ]);
                    em += 1;
                }
                end_mark_count = 0;
            }
            inputs = true;
            if self.is(&u, b"KEEP") {
                self.expect(b"(")?;
                let p = self.token();
                self.input_sections(c, cur_out, p, true, zero_addr)?;
                self.expect(b")")?;
                continue;
            }
            self.input_sections(c, cur_out, u, false, zero_addr)?;
        }
        if !zero_addr {
            let mut em = 0;
            while em < end_mark_count {
                let (ms, me) = end_marks[em];
                c.arg(b"--define");
                c.arg_joined(&[
                    &self.text[ms..me],
                    b"=__stop_",
                    &self.names[cur_out.0..cur_out.1],
                ]);
                em += 1;
            }
        }
        let mut reg_id: i32 = -1;
        let mut after = self.peek();
        if self.is(&after, b">") {
            self.token();
            let reg = self.token();
            let mut rname = [0u8; 128];
            let rl = (reg.end - reg.start).min(128);
            rname[..rl].copy_from_slice(&self.text[reg.start..reg.start + rl]);
            if let Some(ri) = self.find_region(&rname[..rl]) {
                reg_id = ri as i32;
                if !self.regions[ri].used {
                    if start.is_none() {
                        start = Some(self.regions[ri].origin);
                    }
                    self.regions[ri].used = true;
                } else {
                    start = None;
                }
            }
            after = self.peek();
        }
        if self.is(&after, b"AT") {
            self.token();
            let gt = self.peek();
            if self.is(&gt, b">") {
                self.token();
                let _lma_reg = self.token();
            }
        } else if self.is(&after, b"=") {
            self.token();
            let _fill = self.token();
        }
        if zero_addr {
            return Ok(());
        }
        if let Some((s, e)) = start {
            c.arg(b"--section-start");
            c.arg_joined(&[
                &self.names[first_out.0..first_out.1],
                b"=",
                &self.text[s..e],
            ]);
        }
        if let Some((s, e)) = align {
            let mut si = 0;
            while si < sub_count {
                let so = sub_outs[si];
                c.arg(b"--align");
                c.arg_joined(&[&self.names[so.0..so.1], b"=", &self.text[s..e]]);
                si += 1;
            }
        }
        let mut si = 0;
        while si < sub_count {
            if self.order_count == SECTIONS {
                return Err(self.unsupported(b"more than 512 output sections", &name));
            }
            self.order[self.order_count] = (sub_outs[si].0, sub_outs[si].1, reg_id);
            self.order_count += 1;
            self.last_out = Some(sub_outs[si]);
            si += 1;
        }
        Ok(())
    }

    fn discard(&mut self, c: &mut Commands) -> Result<(), Unsupported> {
        self.expect(b":")?;
        self.expect(b"{")?;
        loop {
            let u = self.token();
            if u.kind == Kind::End {
                return Err(self.unsupported(b"an unclosed /DISCARD/", &u));
            }
            if self.is(&u, b"}") {
                return Ok(());
            }
            if self.is(&u, b";") {
                continue;
            }
            let kept = self.is(&u, b"KEEP");
            let files = if kept {
                self.expect(b"(")?;
                self.token()
            } else {
                u
            };
            if !self.is(&files, b"*") {
                return Err(self.unsupported(b"input sections chosen by file name", &files));
            }
            self.expect(b"(")?;
            loop {
                let p = self.token();
                if self.is(&p, b")") {
                    break;
                }
                if p.kind == Kind::End {
                    return Err(self.unsupported(b"an unclosed input section list", &p));
                }
                c.arg(b"--discard");
                c.arg(&self.text[p.start..p.end]);
            }
            if kept {
                self.expect(b")")?;
            }
        }
    }

    fn input_sections(
        &mut self,
        c: &mut Commands,
        out: (usize, usize),
        files: Token,
        keep: bool,
        zero_addr: bool,
    ) -> Result<(), Unsupported> {
        if !self.is(&files, b"*") {
            return Err(self.unsupported(b"input sections chosen by file name", &files));
        }
        self.expect(b"(")?;
        loop {
            let s = self.token();
            if s.kind == Kind::End {
                return Err(self.unsupported(b"an unclosed input section list", &s));
            }
            if self.is(&s, b")") {
                return Ok(());
            }
            if self.is(&s, b"SORT")
                || self.is(&s, b"SORT_BY_NAME")
                || self.is(&s, b"SORT_BY_INIT_PRIORITY")
            {
                self.expect(b"(")?;
                loop {
                    let p = self.token();
                    if self.is(&p, b")") {
                        break;
                    }
                    if p.kind == Kind::End {
                        return Err(self.unsupported(b"an unclosed SORT", &p));
                    }
                    let pattern = &self.text[p.start..p.end];
                    if !zero_addr && pattern != b"COMMON" {
                        if !default_group(&self.names[out.0..out.1], pattern) {
                            c.arg(b"--group");
                            c.arg_joined(&[&self.names[out.0..out.1], b"=", pattern]);
                        }
                        c.arg(b"--sort-by-name");
                        c.arg(pattern);
                        if keep {
                            c.arg(b"--keep");
                            c.arg(pattern);
                        }
                    }
                }
                continue;
            }
            if self.is(&s, b"SORT_BY_ALIGNMENT") || self.is(&s, b"EXCLUDE_FILE") {
                return Err(self.unsupported(feature_name(&self.text[s.start..s.end]), &s));
            }
            let section = &self.text[s.start..s.end];
            if !zero_addr && section != b"COMMON" {
                if !default_group(&self.names[out.0..out.1], section) {
                    c.arg(b"--group");
                    c.arg_joined(&[&self.names[out.0..out.1], b"=", section]);
                }
                if keep {
                    c.arg(b"--keep");
                    c.arg(section);
                }
            }
        }
    }
}

fn default_group(out: &[u8], pattern: &[u8]) -> bool {
    if pattern == out {
        return true;
    }
    if pattern.len() == out.len() + 2
        && &pattern[..out.len()] == out
        && pattern[out.len()] == b'.'
        && pattern[out.len() + 1] == b'*'
    {
        return true;
    }
    false
}

fn is_number(s: &[u8]) -> bool {
    if s.is_empty() {
        return false;
    }
    let mut end = s.len();
    if s[end - 1] == b'K' || s[end - 1] == b'M' {
        end -= 1;
    }
    if end > 2 && (s[..2] == *b"0x" || s[..2] == *b"0X") {
        let mut i = 2;
        while i < end {
            if !s[i].is_ascii_hexdigit() {
                return false;
            }
            i += 1;
        }
        return true;
    }
    let mut i = 0;
    while i < end {
        if !s[i].is_ascii_digit() {
            return false;
        }
        i += 1;
    }
    end > 0
}

fn feature_name(word: &[u8]) -> &'static [u8] {
    match word {
        b"MEMORY" => b"MEMORY",
        b"PHDRS" => b"PHDRS",
        b"INSERT" => b"INSERT",
        b"OVERLAY" => b"OVERLAY",
        b"PROVIDE" => b"PROVIDE",
        b"PROVIDE_HIDDEN" => b"PROVIDE_HIDDEN",
        b"ASSERT" => b"ASSERT",
        b"INCLUDE" => b"INCLUDE",
        b"SORT" | b"SORT_BY_NAME" | b"SORT_BY_ALIGNMENT" => b"SORT",
        b"EXCLUDE_FILE" => b"EXCLUDE_FILE",
        b"SEARCH_DIR" => b"SEARCH_DIR",
        b"INPUT" => b"INPUT",
        b"GROUP" => b"GROUP",
        b"TARGET" => b"TARGET",
        b"STARTUP" => b"STARTUP",
        _ => b"a script command this reader does not know",
    }
}
