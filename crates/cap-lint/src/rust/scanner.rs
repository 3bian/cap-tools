// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::window::input::Input;

use super::Kind;
use super::RING;
use super::Token;
use super::WORD;
use super::ident_continue;
use super::ident_start;
use super::white;
use super::width;

pub struct Scanner {
    pub(super) at: u64,
    pub(super) line: u32,
    pub(super) line_start: u64,
    pub(super) space: bool,
    pub(super) ring: [Token; RING],
    pub(super) filled: usize,
    pub(super) done: bool,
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

    pub(super) fn byte(system: &mut System, input: &mut Input, at: u64) -> Option<u8> {
        match input.byte(system, at) {
            Ok(Some(b)) => Some(b),
            _ => None,
        }
    }

    pub(super) fn copy(system: &mut System, input: &mut Input, from: u64, to: u64, out: &mut [u8]) -> usize {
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

    pub(super) fn get(&mut self, system: &mut System, input: &mut Input, k: usize) -> Option<Token> {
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

    pub(super) fn is(system: &mut System, input: &mut Input, at: u64, c: u8) -> bool {
        Scanner::byte(system, input, at) == Some(c)
    }

    pub(super) fn more(&mut self, system: &mut System, input: &mut Input) -> bool {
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

    pub(super) fn newline(&mut self, at: u64) {
        self.line += 1;
        self.line_start = at + 1;
    }

    pub(super) fn push(&mut self, kind: Kind, start: u64, line: u32, column: u32, text: &[u8]) {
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
}
