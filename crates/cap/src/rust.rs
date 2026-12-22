// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::text::words::one_of;
use cap_common::window::input::Input;

pub const WORD: usize = 96;
const RING: usize = 2048;
const LOOK: usize = 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ident,
    Lifetime,
    Literal,
    Punct,
}

#[derive(Clone, Copy)]
pub struct Token {
    pub kind: Kind,
    pub text: [u8; WORD],
    pub length: usize,
    pub line: u32,
    pub column: u32,
    pub offset: u64,
    pub space_before: bool,
}

impl Token {
    fn empty() -> Token {
        Token {
            kind: Kind::Punct,
            text: [0; WORD],
            length: 0,
            line: 0,
            column: 0,
            offset: 0,
            space_before: false,
        }
    }

    pub fn text(&self) -> &[u8] {
        &self.text[..self.length]
    }

    pub fn punct(&self, p: &[u8]) -> bool {
        self.kind == Kind::Punct && self.text() == p
    }

    pub fn ident(&self, p: &[u8]) -> bool {
        self.kind == Kind::Ident && self.text() == p
    }
}

static FORBIDDEN_NAMES: [&[u8]; 24] = [
    b"Arc",
    b"BTreeMap",
    b"BTreeSet",
    b"BinaryHeap",
    b"Box",
    b"Cell",
    b"HashMap",
    b"HashSet",
    b"LinkedList",
    b"Mutex",
    b"Rc",
    b"RefCell",
    b"String",
    b"Vec",
    b"VecDeque",
    b"async",
    b"await",
    b"dyn",
    b"for",
    b"macro_rules",
    b"move",
    b"trait",
    b"where",
    b"yield",
];

static FORBIDDEN_METHODS: [&[u8]; 10] = [
    b"chars",
    b"chunks",
    b"collect",
    b"enumerate",
    b"into_iter",
    b"iter",
    b"iter_mut",
    b"rev",
    b"windows",
    b"zip",
];

static GENERIC_TYPES: [&[u8]; 2] = [b"Option", b"Result"];
static DERIVES: [&[u8]; 4] = [b"Clone", b"Copy", b"Eq", b"PartialEq"];
static MACROS: [&[u8]; 1] = [b"include_bytes"];

fn ident_start(c: u8) -> bool {
    c == b'_' || c.is_ascii_alphabetic() || c >= 0x80
}

fn ident_continue(c: u8) -> bool {
    c == b'_' || c.is_ascii_alphanumeric() || c >= 0x80
}

fn white(c: u8) -> bool {
    c == b' ' || c == b'\t' || c == b'\n' || c == b'\r' || c == 0x0b || c == 0x0c
}

fn width(c: u8) -> u64 {
    if c >= 0xf0 {
        4
    } else if c >= 0xe0 {
        3
    } else if c >= 0xc0 {
        2
    } else {
        1
    }
}

pub struct Finding {
    pub line: u32,
    pub column: u32,
    pub offset: u64,
    pub message: [u8; 256],
    pub length: usize,
}

impl Finding {
    fn new(t: &Token, parts: &[&[u8]]) -> Finding {
        let mut f = Finding {
            line: t.line,
            column: t.column,
            offset: t.offset,
            message: [0; 256],
            length: 0,
        };
        let mut k = 0;
        while k < parts.len() {
            let p = parts[k];
            let mut i = 0;
            while i < p.len() && f.length < 256 {
                f.message[f.length] = p[i];
                f.length += 1;
                i += 1;
            }
            k += 1;
        }
        f
    }

    pub fn message(&self) -> &[u8] {
        &self.message[..self.length]
    }
}

pub struct Scanner {
    at: u64,
    line: u32,
    line_start: u64,
    space: bool,
    ring: [Token; RING],
    filled: usize,
    done: bool,
}

impl Scanner {
    pub fn new() -> Scanner {
        Scanner {
            at: 0,
            line: 1,
            line_start: 0,
            space: true,
            ring: [Token::empty(); RING],
            filled: 0,
            done: false,
        }
    }

    fn byte(system: &mut System, input: &mut Input, at: u64) -> Option<u8> {
        match input.byte(system, at) {
            Ok(Some(b)) => Some(b),
            _ => None,
        }
    }

    fn is(system: &mut System, input: &mut Input, at: u64, c: u8) -> bool {
        Scanner::byte(system, input, at) == Some(c)
    }

    fn newline(&mut self, at: u64) {
        self.line += 1;
        self.line_start = at + 1;
    }

    fn push(&mut self, kind: Kind, start: u64, line: u32, column: u32, text: &[u8]) {
        let mut t = Token::empty();
        t.kind = kind;
        t.line = line;
        t.column = column;
        t.offset = start;
        t.space_before = self.space;
        let n = if text.len() > WORD { WORD } else { text.len() };
        t.text[..n].copy_from_slice(&text[..n]);
        t.length = n;
        self.ring[self.filled % RING] = t;
        self.filled += 1;
        self.space = false;
    }

    fn copy(system: &mut System, input: &mut Input, from: u64, to: u64, out: &mut [u8]) -> usize {
        let mut n = 0;
        let mut i = from;
        while i < to && n < out.len() {
            match Scanner::byte(system, input, i) {
                Some(b) => out[n] = b,
                None => break,
            }
            n += 1;
            i += 1;
        }
        n
    }

    fn more(&mut self, system: &mut System, input: &mut Input) -> bool {
        loop {
            let i = self.at;
            let c = match Scanner::byte(system, input, i) {
                Some(c) => c,
                None => {
                    self.done = true;
                    return false;
                }
            };
            if white(c) {
                if c == b'\n' {
                    self.newline(i);
                }
                self.space = true;
                self.at += 1;
                continue;
            }
            if c == b'/' && Scanner::is(system, input, i + 1, b'/') {
                let mut j = i;
                while let Some(d) = Scanner::byte(system, input, j) {
                    if d == b'\n' {
                        break;
                    }
                    j += 1;
                }
                self.at = j;
                self.space = true;
                continue;
            }
            if c == b'/' && Scanner::is(system, input, i + 1, b'*') {
                let mut depth = 0;
                let mut j = i;
                while let Some(d) = Scanner::byte(system, input, j) {
                    if d == b'/' && Scanner::is(system, input, j + 1, b'*') {
                        depth += 1;
                        j += 2;
                    } else if d == b'*' && Scanner::is(system, input, j + 1, b'/') {
                        depth -= 1;
                        j += 2;
                        if depth == 0 {
                            break;
                        }
                    } else {
                        if d == b'\n' {
                            self.newline(j);
                        }
                        j += 1;
                    }
                }
                self.at = j;
                self.space = true;
                continue;
            }
            let line = self.line;
            let column = (i - self.line_start + 1) as u32;
            let raw_at = if c == b'r' {
                Some(i + 1)
            } else if c == b'b' && Scanner::is(system, input, i + 1, b'r') {
                Some(i + 2)
            } else {
                None
            };
            if let Some(start) = raw_at {
                let mut j = start;
                let mut hashes = 0;
                while Scanner::is(system, input, j, b'#') {
                    hashes += 1;
                    j += 1;
                }
                if Scanner::is(system, input, j, b'"') {
                    j += 1;
                    while let Some(d) = Scanner::byte(system, input, j) {
                        if d == b'\n' {
                            self.newline(j);
                        }
                        if d == b'"' {
                            let mut k = 0;
                            while k < hashes && Scanner::is(system, input, j + 1 + k, b'#') {
                                k += 1;
                            }
                            if k == hashes {
                                j += 1 + hashes;
                                break;
                            }
                        }
                        j += 1;
                    }
                    self.push(Kind::Literal, i, line, column, b"\"raw\"");
                    self.at = j;
                    return true;
                }
                if c == b'r'
                    && hashes == 1
                    && let Some(d) = Scanner::byte(system, input, j)
                    && ident_start(d)
                {
                    let begin = j;
                    while let Some(e) = Scanner::byte(system, input, j) {
                        if !ident_continue(e) {
                            break;
                        }
                        j += 1;
                    }
                    let mut w = [0u8; WORD];
                    let n = Scanner::copy(system, input, begin, j, &mut w);
                    self.push(Kind::Ident, i, line, column, &w[..n]);
                    self.at = j;
                    return true;
                }
            }
            if c == b'"' || ((c == b'b' || c == b'c') && Scanner::is(system, input, i + 1, b'"')) {
                let mut j = if c == b'"' { i + 1 } else { i + 2 };
                while let Some(d) = Scanner::byte(system, input, j) {
                    if d == b'"' {
                        break;
                    }
                    if d == b'\\' {
                        j += 1;
                    }
                    if Scanner::is(system, input, j, b'\n') {
                        self.newline(j);
                    }
                    j += 1;
                }
                self.push(Kind::Literal, i, line, column, b"\"string\"");
                self.at = j + 1;
                return true;
            }
            if c == b'b' && Scanner::is(system, input, i + 1, b'\'') {
                let mut j = i + 2;
                while let Some(d) = Scanner::byte(system, input, j) {
                    if d == b'\'' {
                        break;
                    }
                    if d == b'\\' {
                        j += 1;
                    }
                    j += 1;
                }
                self.push(Kind::Literal, i, line, column, b"'c'");
                self.at = j + 1;
                return true;
            }
            if c == b'\'' {
                if Scanner::is(system, input, i + 1, b'\\') {
                    let mut j = i + 2;
                    while let Some(d) = Scanner::byte(system, input, j) {
                        if d == b'\'' {
                            break;
                        }
                        j += 1;
                    }
                    self.push(Kind::Literal, i, line, column, b"'c'");
                    self.at = j + 1;
                    return true;
                }
                let w = match Scanner::byte(system, input, i + 1) {
                    Some(d) => width(d),
                    None => 1,
                };
                if Scanner::is(system, input, i + 1 + w, b'\'') {
                    self.push(Kind::Literal, i, line, column, b"'c'");
                    self.at = i + 2 + w;
                    return true;
                }
                let mut j = i + 1;
                while let Some(d) = Scanner::byte(system, input, j) {
                    if !ident_continue(d) {
                        break;
                    }
                    j += 1;
                }
                let mut t = [0u8; WORD];
                let n = Scanner::copy(system, input, i, j, &mut t);
                self.push(Kind::Lifetime, i, line, column, &t[..n]);
                self.at = j;
                return true;
            }
            if ident_start(c) {
                let mut j = i;
                while let Some(d) = Scanner::byte(system, input, j) {
                    if !ident_continue(d) {
                        break;
                    }
                    j += 1;
                }
                let mut t = [0u8; WORD];
                let n = Scanner::copy(system, input, i, j, &mut t);
                self.push(Kind::Ident, i, line, column, &t[..n]);
                self.at = j;
                return true;
            }
            if c.is_ascii_digit() {
                let mut j = i;
                while let Some(d) = Scanner::byte(system, input, j) {
                    let fraction = d == b'.'
                        && match Scanner::byte(system, input, j + 1) {
                            Some(e) => e.is_ascii_digit(),
                            None => false,
                        };
                    if !(ident_continue(d) || fraction) {
                        break;
                    }
                    j += 1;
                }
                self.push(Kind::Literal, i, line, column, b"0");
                self.at = j;
                return true;
            }
            let w = width(c);
            let mut t = [0u8; 4];
            let n = Scanner::copy(system, input, i, i + w, &mut t);
            self.push(Kind::Punct, i, line, column, &t[..n]);
            self.at = i + w;
            return true;
        }
    }

    fn get(&mut self, system: &mut System, input: &mut Input, k: usize) -> Option<Token> {
        while k >= self.filled && !self.done {
            if !self.more(system, input) {
                break;
            }
        }
        if k >= self.filled || self.filled - k > RING {
            return None;
        }
        Some(self.ring[k % RING])
    }
}

fn punct_at(s: &mut Scanner, system: &mut System, input: &mut Input, k: usize, p: &[u8]) -> bool {
    match s.get(system, input, k) {
        Some(t) => t.punct(p),
        None => false,
    }
}

fn closure_start(s: &mut Scanner, system: &mut System, input: &mut Input, i: usize) -> bool {
    let t = match s.get(system, input, i) {
        Some(t) => t,
        None => return false,
    };
    if !t.punct(b"|") || i == 0 {
        return false;
    }
    let before = match s.get(system, input, i - 1) {
        Some(b) => b,
        None => return false,
    };
    if before.punct(b"|") && !t.space_before {
        return false;
    }
    if let Some(n) = s.get(system, input, i + 1)
        && n.punct(b"=")
        && !n.space_before
    {
        return false;
    }
    let mut two_before = Token::empty();
    if i >= 2
        && let Some(b) = s.get(system, input, i - 2)
    {
        two_before = b;
    }
    let assign = before.punct(b"=")
        && !(i >= 2
            && !before.space_before
            && (two_before.punct(b"=")
                || two_before.punct(b"!")
                || two_before.punct(b"<")
                || two_before.punct(b">")));
    let arrow = before.punct(b">") && i >= 2 && two_before.punct(b"=") && !before.space_before;
    assign
        || arrow
        || before.punct(b"(")
        || before.punct(b",")
        || before.punct(b"{")
        || before.punct(b";")
        || before.ident(b"return")
}

fn matching_angle(
    s: &mut Scanner,
    system: &mut System,
    input: &mut Input,
    i: usize,
) -> Option<usize> {
    let mut depth = 0;
    let mut j = i;
    while j < i + LOOK {
        let t = s.get(system, input, j)?;
        if t.punct(b"<") {
            depth += 1;
        } else if t.punct(b">")
            && !(j > 0 && punct_at(s, system, input, j - 1, b"-") && !t.space_before)
        {
            depth -= 1;
            if depth == 0 {
                return Some(j);
            }
        } else if t.punct(b";") || t.punct(b"{") || t.punct(b"}") {
            return None;
        }
        j += 1;
    }
    None
}

fn push(out: &mut [Finding], count: &mut usize, f: Finding) {
    if *count < out.len() {
        out[*count] = f;
        *count += 1;
    }
}

fn token(
    s: &mut Scanner,
    system: &mut System,
    input: &mut Input,
    i: usize,
    out: &mut [Finding],
    count: &mut usize,
) {
    let x = match s.get(system, input, i) {
        Some(x) => x,
        None => return,
    };
    let next = s.get(system, input, i + 1);
    let after = s.get(system, input, i + 2);
    if x.kind == Kind::Ident && one_of(x.text(), &FORBIDDEN_NAMES) {
        push(
            out,
            count,
            Finding::new(&x, &[b"`", x.text(), b"` is outside base Rust"]),
        );
    }
    let next_angle = match next {
        Some(t) => t.punct(b"<") && !t.space_before,
        None => false,
    };
    if x.kind == Kind::Ident && next_angle && !one_of(x.text(), &GENERIC_TYPES) {
        let lifetimes_only = match matching_angle(s, system, input, i + 1) {
            Some(end) => {
                let mut all = true;
                let mut k = i + 2;
                while k < end {
                    match s.get(system, input, k) {
                        Some(y) => {
                            if !(y.kind == Kind::Lifetime || y.punct(b",")) {
                                all = false;
                            }
                        }
                        None => all = false,
                    }
                    k += 1;
                }
                all
            }
            None => false,
        };
        if !lifetimes_only {
            push(
                out,
                count,
                Finding::new(
                    &x,
                    &[b"generic `", x.text(), b"<...>` is outside base Rust"],
                ),
            );
        }
    }
    let next_colon = match next {
        Some(t) => t.punct(b":") && !t.space_before,
        None => false,
    };
    let after_angle = match after {
        Some(t) => t.punct(b"<") && !t.space_before,
        None => false,
    };
    if x.punct(b":") && next_colon && after_angle {
        push(
            out,
            count,
            Finding::new(&x, &[b"turbofish `::<` is outside base Rust"]),
        );
    }
    if x.ident(b"impl")
        && i > 0
        && let Some(b) = s.get(system, input, i - 1)
        && (b.punct(b":") || b.punct(b">") || b.punct(b"(") || b.punct(b",") || b.punct(b"&"))
    {
        push(
            out,
            count,
            Finding::new(&x, &[b"`impl Trait` is outside base Rust"]),
        );
    }
    let next_bang = match next {
        Some(t) => t.punct(b"!") && !t.space_before,
        None => false,
    };
    let after_open = match after {
        Some(t) => t.punct(b"(") || t.punct(b"[") || t.punct(b"{"),
        None => false,
    };
    if x.kind == Kind::Ident && next_bang && after_open && !one_of(x.text(), &MACROS) {
        push(
            out,
            count,
            Finding::new(&x, &[b"macro `", x.text(), b"!` is outside base Rust"]),
        );
    }
    let next_bracket = match next {
        Some(t) => t.punct(b"["),
        None => false,
    };
    let after_derive = match after {
        Some(t) => t.ident(b"derive"),
        None => false,
    };
    if x.punct(b"#") && next_bracket && after_derive {
        let mut j = i + 4;
        while let Some(t) = s.get(system, input, j) {
            if t.punct(b")") {
                break;
            }
            if t.kind == Kind::Ident && !one_of(t.text(), &DERIVES) && *count < out.len() {
                out[*count] = Finding::new(&t, &[b"derive `", t.text(), b"` is outside base Rust"]);
                *count += 1;
            }
            j += 1;
            if j > i + LOOK {
                break;
            }
        }
    }
    let method = match next {
        Some(t) => t.kind == Kind::Ident && one_of(t.text(), &FORBIDDEN_METHODS),
        None => false,
    };
    let after_paren = match after {
        Some(t) => t.punct(b"("),
        None => false,
    };
    if x.punct(b".")
        && method
        && after_paren
        && *count < out.len()
        && let Some(m) = next
    {
        out[*count] = Finding::new(
            &x,
            &[b"iterator method `.", m.text(), b"()` is outside base Rust"],
        );
        *count += 1;
    }
    if closure_start(s, system, input, i) && *count < out.len() {
        out[*count] = Finding::new(&x, &[b"closure is outside base Rust"]);
        *count += 1;
    }
}

pub fn in_system(path: &[u8]) -> bool {
    let needle: &[u8] = b"cap-common/src/system/";
    if path.len() < needle.len() {
        return false;
    }
    let mut i = 0;
    while i + needle.len() <= path.len() {
        if &path[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

pub struct Checker {
    pub scanner: Scanner,
    pub next: usize,
}

impl Checker {
    pub fn new() -> Checker {
        Checker {
            scanner: Scanner::new(),
            next: 0,
        }
    }

    pub fn step(
        &mut self,
        system: &mut System,
        input: &mut Input,
        out: &mut [Finding],
    ) -> Option<usize> {
        let i = self.next;
        self.scanner.get(system, input, i)?;
        let mut count = 0;
        token(&mut self.scanner, system, input, i, out, &mut count);
        self.next += 1;
        Some(count)
    }
}

impl Finding {
    pub fn empty() -> Finding {
        Finding {
            line: 0,
            column: 0,
            offset: 0,
            message: [0; 256],
            length: 0,
        }
    }
}
