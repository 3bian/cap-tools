// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::commands::Commands;
use cap_common::text::number::decimal;

pub const SIZE: usize = 1 << 20;
pub const SECTIONS: usize = 1024;
const REGIONS: usize = 16;
const MARKS: usize = 64;
const NAMES: usize = 32768;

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

#[derive(Clone, Copy)]
enum Expr {
    Num(u64),
    Dot(i64),
    Sym {
        name: (usize, usize),
        offset: i64,
    },
    Diff {
        lhs_dot: bool,
        lhs: (usize, usize),
        rhs: (usize, usize),
    },
    AddrOffset {
        sec: (usize, usize),
        offset: i64,
    },
    Sizeof {
        sec: (usize, usize),
    },
    Align(u64),
    SizeofHeaders,
    Complex,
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
    pending_start: Option<u64>,
    pending_align: Option<u64>,
    marks: [(usize, usize); MARKS],
    mark_count: usize,
    load_offset_emitted: bool,
    pub version_local: bool,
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

fn format_num(v: u64, out: &mut [u8; 32]) -> usize {
    if v >= 0x10000 {
        out[0] = b'0';
        out[1] = b'x';
        let mut tmp = [0u8; 16];
        let mut n = 0;
        let mut x = v;
        while x > 0 {
            let d = (x & 0xf) as u8;
            tmp[n] = if d < 10 { b'0' + d } else { b'a' + (d - 10) };
            x >>= 4;
            n += 1;
        }
        let mut i = 0;
        while i < n {
            out[2 + i] = tmp[n - 1 - i];
            i += 1;
        }
        2 + n
    } else {
        decimal(v, out)
    }
}

fn parse_u64(s: &[u8]) -> Option<u64> {
    if s.is_empty() {
        return None;
    }
    let (neg, body) = if s[0] == b'-' {
        (true, &s[1..])
    } else {
        (false, s)
    };
    if body.is_empty() {
        return None;
    }
    let mut end = body.len();
    let mut mul = 1u64;
    if body[end - 1] == b'K' || body[end - 1] == b'k' {
        mul = 1024;
        end -= 1;
    } else if body[end - 1] == b'M' || body[end - 1] == b'm' {
        mul = 1024 * 1024;
        end -= 1;
    }
    if end == 0 {
        return None;
    }
    let (radix, start) = if end > 2 && (body[0] == b'0' && (body[1] == b'x' || body[1] == b'X')) {
        (16u64, 2usize)
    } else {
        (10u64, 0usize)
    };
    if start >= end {
        return None;
    }
    let mut val = 0u64;
    let mut i = start;
    while i < end {
        let c = body[i];
        let d = if c.is_ascii_digit() {
            (c - b'0') as u64
        } else if radix == 16 && (b'a'..=b'f').contains(&c) {
            (c - b'a' + 10) as u64
        } else if radix == 16 && (b'A'..=b'F').contains(&c) {
            (c - b'A' + 10) as u64
        } else {
            return None;
        };
        if d >= radix {
            return None;
        }
        val = val.wrapping_mul(radix).wrapping_add(d);
        i += 1;
    }
    let scaled = val.wrapping_mul(mul);
    Some(if neg {
        0u64.wrapping_sub(scaled)
    } else {
        scaled
    })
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
            load_offset_emitted: false,
            version_local: false,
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

    fn version_block(&mut self) -> Result<(), Unsupported> {
        self.expect(b"{")?;
        let mut depth = 1u32;
        while depth > 0 {
            let u = self.token();
            if u.kind == Kind::End {
                return Err(self.unsupported(b"an unclosed VERSION", &u));
            }
            if self.is(&u, b"local") {
                self.version_local = true;
            } else if self.is(&u, b"{") {
                depth += 1;
            } else if self.is(&u, b"}") {
                depth -= 1;
            }
        }
        Ok(())
    }

    fn parse_expr(&mut self) -> Result<Expr, Unsupported> {
        self.parse_bit_or()
    }

    fn parse_bit_or(&mut self) -> Result<Expr, Unsupported> {
        let mut left = self.parse_bit_and()?;
        loop {
            let p = self.peek();
            if self.is(&p, b"|") {
                self.token();
                let right = self.parse_bit_and()?;
                left = match (left, right) {
                    (Expr::Num(a), Expr::Num(b)) => Expr::Num(a | b),
                    _ => Expr::Complex,
                };
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_bit_and(&mut self) -> Result<Expr, Unsupported> {
        let mut left = self.parse_shift()?;
        loop {
            let p = self.peek();
            if self.is(&p, b"&") {
                self.token();
                let right = self.parse_shift()?;
                left = match (left, right) {
                    (Expr::Num(a), Expr::Num(b)) => Expr::Num(a & b),
                    _ => Expr::Complex,
                };
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_shift(&mut self) -> Result<Expr, Unsupported> {
        let mut left = self.parse_add()?;
        loop {
            let p = self.peek();
            if self.is(&p, b"<") || self.is(&p, b">") {
                let saved = (self.at, self.line, self.peeked);
                let first = self.token();
                let second = self.peek();
                if second.start == first.end
                    && ((self.is(&first, b"<") && self.is(&second, b"<"))
                        || (self.is(&first, b">") && self.is(&second, b">")))
                {
                    self.token();
                    let right = self.parse_add()?;
                    let shl = self.is(&first, b"<");
                    left = match (left, right) {
                        (Expr::Num(a), Expr::Num(b)) => {
                            let s = (b & 63) as u32;
                            Expr::Num(if shl {
                                a.wrapping_shl(s)
                            } else {
                                a.wrapping_shr(s)
                            })
                        }
                        _ => Expr::Complex,
                    };
                    continue;
                }
                self.at = saved.0;
                self.line = saved.1;
                self.peeked = saved.2;
                break;
            }
            break;
        }
        Ok(left)
    }

    fn parse_add(&mut self) -> Result<Expr, Unsupported> {
        let mut left = self.parse_mul()?;
        loop {
            let p = self.peek();
            if self.is(&p, b"+") || self.is(&p, b"-") {
                let is_add = self.is(&p, b"+");
                self.token();
                let right = self.parse_mul()?;
                left = combine_add(left, right, is_add);
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_mul(&mut self) -> Result<Expr, Unsupported> {
        let mut left = self.parse_unary()?;
        loop {
            let p = self.peek();
            if self.is(&p, b"*") || self.is(&p, b"/") {
                let is_mul = self.is(&p, b"*");
                self.token();
                let right = self.parse_unary()?;
                left = match (left, right) {
                    (Expr::Num(a), Expr::Num(b)) => {
                        if is_mul {
                            Expr::Num(a.wrapping_mul(b))
                        } else {
                            match a.checked_div(b) {
                                Some(q) => Expr::Num(q),
                                None => Expr::Complex,
                            }
                        }
                    }
                    _ => Expr::Complex,
                };
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, Unsupported> {
        let p = self.peek();
        if self.is(&p, b"-") {
            self.token();
            let v = self.parse_unary()?;
            return Ok(match v {
                Expr::Num(n) => Expr::Num(0u64.wrapping_sub(n)),
                _ => Expr::Complex,
            });
        }
        if self.is(&p, b"+") {
            self.token();
            return self.parse_unary();
        }
        if self.is(&p, b"~") {
            self.token();
            let v = self.parse_unary()?;
            return Ok(match v {
                Expr::Num(n) => Expr::Num(!n),
                _ => Expr::Complex,
            });
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<Expr, Unsupported> {
        let t = self.token();
        if t.kind == Kind::End {
            return Err(self.unsupported(b"syntax this reader does not know", &t));
        }
        if self.is(&t, b"(") {
            let inner = self.parse_expr()?;
            self.expect(b")")?;
            return Ok(inner);
        }
        if self.is(&t, b"ABSOLUTE") {
            self.expect(b"(")?;
            let inner = self.parse_expr()?;
            self.expect(b")")?;
            return Ok(inner);
        }
        if self.is(&t, b"ALIGN") {
            self.expect(b"(")?;
            let first = self.parse_expr()?;
            let comma = self.peek();
            let align_expr = if self.is(&comma, b",") {
                self.token();
                self.parse_expr()?
            } else {
                first
            };
            self.expect(b")")?;
            return match align_expr {
                Expr::Num(n) => Ok(Expr::Align(if n == 0 { 1 } else { n })),
                _ => Err(self.unsupported(b"ALIGN of something not a number", &t)),
            };
        }
        if self.is(&t, b"ADDR") || self.is(&t, b"LOADADDR") {
            self.expect(b"(")?;
            let sec = self.token();
            self.expect(b")")?;
            return Ok(Expr::AddrOffset {
                sec: (sec.start, sec.end),
                offset: 0,
            });
        }
        if self.is(&t, b"SIZEOF") {
            self.expect(b"(")?;
            let sec = self.token();
            self.expect(b")")?;
            return Ok(Expr::Sizeof {
                sec: (sec.start, sec.end),
            });
        }
        if self.is(&t, b"SIZEOF_HEADERS") {
            return Ok(Expr::SizeofHeaders);
        }
        if self.is(&t, b".") {
            return Ok(Expr::Dot(0));
        }
        if t.kind == Kind::Word {
            let slice = &self.text[t.start..t.end];
            if let Some(n) = parse_u64(slice) {
                return Ok(Expr::Num(n));
            }
            let p = self.peek();
            if self.is(&p, b"(") {
                self.skip_parens()?;
                return Ok(Expr::Complex);
            }
            return Ok(Expr::Sym {
                name: (t.start, t.end),
                offset: 0,
            });
        }
        Err(self.unsupported(b"syntax this reader does not know", &t))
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
            let mut joined = [0u8; 65536];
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

    fn phdrs(&mut self, c: &mut Commands) -> Result<(), Unsupported> {
        self.expect(b"{")?;
        let mut load_count = 0u32;
        loop {
            let t = self.token();
            if t.kind == Kind::End {
                return Err(self.unsupported(b"an unclosed PHDRS", &t));
            }
            if self.is(&t, b"}") {
                break;
            }
            if self.is(&t, b";") {
                continue;
            }
            let kind = self.token();
            if self.is(&kind, b"PT_LOAD") {
                load_count += 1;
            }
            loop {
                let u = self.token();
                if u.kind == Kind::End {
                    return Err(self.unsupported(b"an unclosed PHDRS", &u));
                }
                if self.is(&u, b";") {
                    break;
                }
                if self.is(&u, b"}") {
                    if load_count == 1 {
                        c.arg(b"--single-load");
                    }
                    return Ok(());
                }
            }
        }
        if load_count == 1 {
            c.arg(b"--single-load");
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
        if self.is(&t, b"PHDRS") {
            return self.phdrs(c);
        }
        if self.is(&t, b"VERSION") {
            return self.version_block();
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

    fn emit_define_expr(
        &mut self,
        c: &mut Commands,
        name: Token,
        expr: Expr,
        inside: bool,
        cur_out: Option<(usize, usize)>,
    ) -> Result<(), Unsupported> {
        let mut nb = [0u8; 32];
        match expr {
            Expr::Num(n) => {
                let nl = format_num(n, &mut nb);
                c.arg(b"--define");
                c.arg_joined(&[&self.text[name.start..name.end], b"=", &nb[..nl]]);
            }
            Expr::Dot(0) => {
                if inside {
                    if let Some((os, oe)) = cur_out {
                        c.arg(b"--define");
                        c.arg_joined(&[
                            &self.text[name.start..name.end],
                            b"=__stop_",
                            &self.names[os..oe],
                        ]);
                    }
                } else {
                    if self.mark_count == MARKS {
                        return Err(
                            self.unsupported(b"more than 64 waiting `sym = .` lines", &name)
                        );
                    }
                    self.marks[self.mark_count] = (name.start, name.end);
                    self.mark_count += 1;
                }
            }
            Expr::Dot(off) => {
                if self.is(&name, b"__global_pointer$") && inside {
                    if let Some((os, oe)) = cur_out {
                        let mag = off.unsigned_abs();
                        let nl = format_num(mag, &mut nb);
                        let sign: &[u8] = if off >= 0 { b"+" } else { b"-" };
                        c.arg(b"--define");
                        c.arg_joined(&[
                            &self.text[name.start..name.end],
                            b"=__start_",
                            &self.names[os..oe],
                            sign,
                            &nb[..nl],
                        ]);
                    }
                    return Ok(());
                }
                if inside {
                    if let Some((os, oe)) = cur_out {
                        let mag = off.unsigned_abs();
                        let nl = format_num(mag, &mut nb);
                        let sign: &[u8] = if off >= 0 { b"+" } else { b"-" };
                        c.arg(b"--define");
                        c.arg_joined(&[
                            &self.text[name.start..name.end],
                            b"=__start_",
                            &self.names[os..oe],
                            sign,
                            &nb[..nl],
                        ]);
                    }
                } else if let Some((ls, le)) = self.last_out {
                    let mag = off.unsigned_abs();
                    let nl = format_num(mag, &mut nb);
                    let sign: &[u8] = if off >= 0 { b"+" } else { b"-" };
                    c.arg(b"--define");
                    c.arg_joined(&[
                        &self.text[name.start..name.end],
                        b"=__stop_",
                        &self.names[ls..le],
                        sign,
                        &nb[..nl],
                    ]);
                } else {
                    let base = self.pending_start.unwrap_or(0);
                    let val = base.wrapping_add(off as u64);
                    let nl = format_num(val, &mut nb);
                    c.arg(b"--define");
                    c.arg_joined(&[&self.text[name.start..name.end], b"=", &nb[..nl]]);
                }
            }
            Expr::Sym {
                name: (s, e),
                offset,
            } => {
                if offset == 0 {
                    c.arg(b"--define");
                    c.arg_joined(&[&self.text[name.start..name.end], b"=", &self.text[s..e]]);
                } else {
                    let mag = offset.unsigned_abs();
                    let nl = format_num(mag, &mut nb);
                    let sign: &[u8] = if offset >= 0 { b"+" } else { b"-" };
                    c.arg(b"--define");
                    c.arg_joined(&[
                        &self.text[name.start..name.end],
                        b"=",
                        &self.text[s..e],
                        sign,
                        &nb[..nl],
                    ]);
                }
            }
            Expr::Diff {
                lhs_dot,
                lhs: (ls, le),
                rhs: (rs, re),
            } => {
                if lhs_dot {
                    let out = if inside { cur_out } else { self.last_out };
                    if let Some((os, oe)) = out {
                        c.arg(b"--define");
                        c.arg_joined(&[
                            &self.text[name.start..name.end],
                            b"=__stop_",
                            &self.names[os..oe],
                            b"-",
                            &self.text[rs..re],
                        ]);
                    }
                } else {
                    c.arg(b"--define");
                    c.arg_joined(&[
                        &self.text[name.start..name.end],
                        b"=",
                        &self.text[ls..le],
                        b"-",
                        &self.text[rs..re],
                    ]);
                }
            }
            Expr::AddrOffset {
                sec: (ss, se),
                offset: 0,
            } => {
                c.arg(b"--define");
                c.arg_joined(&[
                    &self.text[name.start..name.end],
                    b"=__start_",
                    &self.text[ss..se],
                ]);
            }
            Expr::Sizeof { sec: (ss, se) } => {
                c.arg(b"--define");
                c.arg_joined(&[
                    &self.text[name.start..name.end],
                    b"=__stop_",
                    &self.text[ss..se],
                    b"-__start_",
                    &self.text[ss..se],
                ]);
            }
            Expr::Align(_) => {
                if inside && let Some((os, oe)) = cur_out {
                    c.arg(b"--define");
                    c.arg_joined(&[
                        &self.text[name.start..name.end],
                        b"=__stop_",
                        &self.names[os..oe],
                    ]);
                }
            }
            Expr::AddrOffset { .. } | Expr::SizeofHeaders | Expr::Complex => {}
        }
        Ok(())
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
        let expr = self.parse_expr()?;
        self.expect(b")")?;
        let semi = self.peek();
        if self.is(&semi, b";") {
            self.token();
        }
        if self.is(&name, b"__global_pointer$") && !inside {
            return Ok(());
        }
        if let Expr::Dot(0) = expr
            && inside
            && let Some((os, oe)) = cur_out
        {
            c.arg(b"--define");
            c.arg_joined(&[
                &self.text[name.start..name.end],
                b"=__start_",
                &self.names[os..oe],
            ]);
            return Ok(());
        }
        self.emit_define_expr(c, name, expr, inside, cur_out)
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

    fn flush_marks_to_last(&mut self, c: &mut Commands) {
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
    }

    fn assignment(
        &mut self,
        c: &mut Commands,
        name: Token,
        inside: bool,
        cur_out: Option<(usize, usize)>,
    ) -> Result<(), Unsupported> {
        self.expect(b"=")?;
        let expr = self.parse_expr()?;
        self.expect(b";")?;
        if self.is(&name, b".") {
            if inside {
                match expr {
                    Expr::Align(_) => return Ok(()),
                    Expr::Sym { offset, .. } if offset > 0 => {
                        if let Some((os, oe)) = cur_out {
                            let mut nb = [0u8; 32];
                            let nl = format_num(offset as u64, &mut nb);
                            c.arg(b"--min-size");
                            c.arg_joined(&[&self.names[os..oe], b"=", &nb[..nl]]);
                        }
                        return Ok(());
                    }
                    _ => return Err(self.unsupported(b"setting . inside an output section", &name)),
                }
            }
            match expr {
                Expr::Align(n) => {
                    self.flush_marks_to_last(c);
                    if n > 1 {
                        self.pending_align = Some(n);
                    }
                }
                Expr::Num(n) => {
                    self.flush_marks_to_last(c);
                    self.pending_start = Some(n);
                }
                Expr::SizeofHeaders => {}
                _ => {
                    return Err(self.unsupported(b"setting . to something not a number", &name));
                }
            }
            return Ok(());
        }
        if !inside && !matches_dot_zero(&expr) {
            self.flush_marks_to_last(c);
        }
        self.emit_define_expr(c, name, expr, inside, cur_out)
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
                let e = self.parse_expr()?;
                self.expect(b")")?;
                match e {
                    Expr::Num(n) => {
                        if n > 1 {
                            align = Some(n);
                        }
                    }
                    _ => return Err(self.unsupported(b"ALIGN of something not a number", &t)),
                }
                t = self.token();
            } else if self.is(&t, b"(") {
                let _attr = self.token();
                self.expect(b")")?;
                t = self.token();
            } else if t.kind == Kind::Word && is_number(&self.text[t.start..t.end]) {
                if self.is(&t, b"0") {
                    zero_addr = true;
                } else if let Some(n) = parse_u64(&self.text[t.start..t.end]) {
                    start = Some(n);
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
                let a = self.parse_expr()?;
                self.expect(b")")?;
                match a {
                    Expr::Num(n) => {
                        let mut nb = [0u8; 32];
                        let nl = format_num(n, &mut nb);
                        c.arg(b"--load-address");
                        c.arg_joined(&[&self.names[cur_out.0..cur_out.1], b"=", &nb[..nl]]);
                    }
                    Expr::AddrOffset { offset, .. } if offset != 0 => {
                        if !self.load_offset_emitted {
                            let lo = 0u64.wrapping_sub(offset as u64);
                            let mut nb = [0u8; 32];
                            let nl = format_num(lo, &mut nb);
                            c.arg(b"--load-offset");
                            c.arg(&nb[..nl]);
                            self.load_offset_emitted = true;
                        }
                    }
                    _ => return Err(self.unsupported(b"AT of something not a number", &t)),
                }
                t = self.token();
            } else if self.is(&t, b"ALIGN") || self.is(&t, b"SUBALIGN") {
                let is_sub = self.is(&t, b"SUBALIGN");
                self.expect(b"(")?;
                let e = self.parse_expr()?;
                self.expect(b")")?;
                match e {
                    Expr::Num(n) => {
                        if n > 1 && (!is_sub || align.is_none()) {
                            align = Some(n);
                        }
                    }
                    _ => {
                        return Err(self.unsupported(
                            if is_sub {
                                b"SUBALIGN of something not a number"
                            } else {
                                b"ALIGN of something not a number"
                            },
                            &t,
                        ));
                    }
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
        let mut sub_outs = [cur_out; 64];
        let mut sub_aligns = [0u64; 64];
        let mut sub_count = 1usize;
        if let Some(a) = align {
            sub_aligns[0] = a;
        }
        let mut inputs = false;
        let mut has_data_stmt = false;
        let mut pending_sub_align = 0u64;
        let mut end_marks = [(0usize, 0usize); 64];
        let mut end_mark_count = 0usize;
        loop {
            let u = self.token();
            if u.kind == Kind::End {
                return Err(self.unsupported(b"an unclosed output section", &u));
            }
            if self.is(&u, b"}") {
                break;
            }
            if self.is(&u, b";") || self.is(&u, b"CONSTRUCTORS") {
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
            if self.is(&u, b"BYTE")
                || self.is(&u, b"SHORT")
                || self.is(&u, b"LONG")
                || self.is(&u, b"QUAD")
            {
                let sz: u64 = if self.is(&u, b"BYTE") {
                    1
                } else if self.is(&u, b"SHORT") {
                    2
                } else if self.is(&u, b"LONG") {
                    4
                } else {
                    8
                };
                self.skip_parens()?;
                let semi = self.peek();
                if self.is(&semi, b";") {
                    self.token();
                }
                if !zero_addr {
                    let mut nb = [0u8; 32];
                    let nl = format_num(sz, &mut nb);
                    c.arg(b"--min-size");
                    c.arg_joined(&[&self.names[cur_out.0..cur_out.1], b"=", &nb[..nl]]);
                    has_data_stmt = true;
                    inputs = true;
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
                self.expect(b"=")?;
                let expr = self.parse_expr()?;
                self.expect(b";")?;
                if self.is(&u, b".") {
                    match expr {
                        Expr::Align(n) => {
                            if !inputs {
                                if n > sub_aligns[sub_count - 1] {
                                    sub_aligns[sub_count - 1] = n;
                                }
                            } else {
                                if has_data_stmt && n > 1 && !zero_addr {
                                    let mut nb = [0u8; 32];
                                    let nl = format_num(n, &mut nb);
                                    c.arg(b"--min-size");
                                    c.arg_joined(&[
                                        &self.names[cur_out.0..cur_out.1],
                                        b"=",
                                        &nb[..nl],
                                    ]);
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
                                    end_mark_count = 0;
                                }
                                if n > 1 {
                                    pending_sub_align = n;
                                }
                            }
                            continue;
                        }
                        Expr::Sym { offset, .. } if offset > 0 => {
                            if !zero_addr {
                                let mut nb = [0u8; 32];
                                let nl = format_num(offset as u64, &mut nb);
                                c.arg(b"--min-size");
                                c.arg_joined(&[&self.names[cur_out.0..cur_out.1], b"=", &nb[..nl]]);
                            }
                            continue;
                        }
                        _ => {
                            return Err(self.unsupported(b"setting . inside an output section", &u));
                        }
                    }
                }
                if matches_dot_zero(&expr) || matches_align(&expr) {
                    if !zero_addr {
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
                    }
                    continue;
                }
                if !zero_addr {
                    self.emit_define_expr(c, u, expr, true, Some(cur_out))?;
                }
                continue;
            }
            if (end_mark_count > 0 || pending_sub_align > 1) && !zero_addr {
                sub_index += 1;
                let mut bcopy = [0u8; 256];
                let bl = (base_slice.1 - base_slice.0).min(256);
                bcopy[..bl].copy_from_slice(&self.text[base_slice.0..base_slice.0 + bl]);
                cur_out = self.save_sub_name(&bcopy[..bl], sub_index);
                if sub_count < sub_outs.len() {
                    sub_outs[sub_count] = cur_out;
                    sub_aligns[sub_count] = pending_sub_align;
                    sub_count += 1;
                }
                pending_sub_align = 0;
                has_data_stmt = false;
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
                    if start.is_none()
                        && let Some(n) = parse_u64(
                            &self.text[self.regions[ri].origin.0..self.regions[ri].origin.1],
                        )
                    {
                        start = Some(n);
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
            after = self.peek();
        }
        while self.is(&after, b":") {
            self.token();
            let _phdr = self.token();
            after = self.peek();
        }
        if self.is(&after, b"=") {
            self.token();
            let _fill = self.token();
        }
        if zero_addr {
            return Ok(());
        }
        if let Some(sv) = start {
            let mut nb = [0u8; 32];
            let nl = format_num(sv, &mut nb);
            c.arg(b"--section-start");
            c.arg_joined(&[&self.names[first_out.0..first_out.1], b"=", &nb[..nl]]);
        }
        let mut si = 0;
        while si < sub_count {
            let so = sub_outs[si];
            let a = if sub_aligns[si] > 1 {
                sub_aligns[si]
            } else if si == 0 {
                align.unwrap_or(0)
            } else {
                0
            };
            if a > 1 {
                let mut nb = [0u8; 32];
                let nl = format_num(a, &mut nb);
                c.arg(b"--align");
                c.arg_joined(&[&self.names[so.0..so.1], b"=", &nb[..nl]]);
            }
            si += 1;
        }
        si = 0;
        while si < sub_count {
            if self.order_count == SECTIONS {
                return Err(self.unsupported(b"more than 1024 output sections", &name));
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
                let mut end = p.end;
                loop {
                    let nxt = self.peek();
                    if nxt.kind == Kind::End || self.is(&nxt, b")") || nxt.start != end {
                        break;
                    }
                    self.token();
                    end = nxt.end;
                }
                c.arg(b"--discard");
                c.arg(&self.text[p.start..end]);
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
                || self.is(&s, b"SORT_BY_ALIGNMENT")
            {
                let by_name = !self.is(&s, b"SORT_BY_ALIGNMENT");
                self.expect(b"(")?;
                loop {
                    let p = self.token();
                    if self.is(&p, b")") {
                        break;
                    }
                    if p.kind == Kind::End {
                        return Err(self.unsupported(b"an unclosed SORT", &p));
                    }
                    let mut end = p.end;
                    loop {
                        let nxt = self.peek();
                        if nxt.kind == Kind::End || self.is(&nxt, b")") || nxt.start != end {
                            break;
                        }
                        self.token();
                        end = nxt.end;
                    }
                    let pattern = &self.text[p.start..end];
                    if !zero_addr && pattern != b"COMMON" {
                        if !default_group(&self.names[out.0..out.1], pattern) {
                            c.arg(b"--group");
                            c.arg_joined(&[&self.names[out.0..out.1], b"=", pattern]);
                        }
                        if by_name {
                            c.arg(b"--sort-by-name");
                            c.arg(pattern);
                        }
                        if keep {
                            c.arg(b"--keep");
                            c.arg(pattern);
                        }
                    }
                }
                continue;
            }
            if self.is(&s, b"EXCLUDE_FILE") {
                return Err(self.unsupported(feature_name(&self.text[s.start..s.end]), &s));
            }
            let mut end = s.end;
            loop {
                let nxt = self.peek();
                if nxt.kind == Kind::End || self.is(&nxt, b")") || nxt.start != end {
                    break;
                }
                self.token();
                end = nxt.end;
            }
            let section = &self.text[s.start..end];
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

fn combine_add(left: Expr, right: Expr, is_add: bool) -> Expr {
    match (left, right) {
        (Expr::Num(a), Expr::Num(b)) => Expr::Num(if is_add {
            a.wrapping_add(b)
        } else {
            a.wrapping_sub(b)
        }),
        (Expr::Dot(o), Expr::Num(b)) => {
            let delta = if is_add {
                b as i64
            } else {
                (0u64.wrapping_sub(b)) as i64
            };
            Expr::Dot(o.wrapping_add(delta))
        }
        (Expr::Sym { name, offset }, Expr::Num(b)) => {
            let delta = if is_add {
                b as i64
            } else {
                (0u64.wrapping_sub(b)) as i64
            };
            Expr::Sym {
                name,
                offset: offset.wrapping_add(delta),
            }
        }
        (Expr::AddrOffset { sec, offset }, Expr::Num(b)) => {
            let delta = if is_add {
                b as i64
            } else {
                (0u64.wrapping_sub(b)) as i64
            };
            Expr::AddrOffset {
                sec,
                offset: offset.wrapping_add(delta),
            }
        }
        (Expr::Dot(0), Expr::Sym { name, offset: 0 }) if !is_add => Expr::Diff {
            lhs_dot: true,
            lhs: (0, 0),
            rhs: name,
        },
        (
            Expr::Sym {
                name: lhs,
                offset: 0,
            },
            Expr::Sym {
                name: rhs,
                offset: 0,
            },
        ) if !is_add => Expr::Diff {
            lhs_dot: false,
            lhs,
            rhs,
        },
        _ => Expr::Complex,
    }
}

fn matches_dot_zero(e: &Expr) -> bool {
    match e {
        Expr::Dot(0) => true,
        _ => false,
    }
}

fn matches_align(e: &Expr) -> bool {
    match e {
        Expr::Align(_) => true,
        _ => false,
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
    parse_u64(s).is_some()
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
