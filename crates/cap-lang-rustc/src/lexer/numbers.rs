// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::kind::Kind;
use crate::problem::Problem;

use super::{Lexer, TOKEN_LIMIT, subsequent};

const SUFFIXES: [&[u8]; 12] = [
    b"i128", b"i16", b"i32", b"i64", b"i8", b"isize", b"u128", b"u16", b"u32", b"u64", b"u8",
    b"usize",
];

impl Lexer {
    pub(super) fn number(&mut self, system: &mut System) -> Result<(), Problem> {
        let start = self.token.start;
        let mut radix: u32 = 10;
        let mut value: u128 = 0;
        let mut digits = 0;
        let mut raw = [0u8; TOKEN_LIMIT];
        let mut raw_len = 0;
        let mut overflow = false;
        if self.peek(system)? == Some(b'0') {
            self.take(system)?;
            digits = 1;
            raw[raw_len] = b'0';
            raw_len += 1;
            match self.peek(system)? {
                Some(b'x') => radix = 16,
                Some(b'o') => radix = 8,
                Some(b'b') => radix = 2,
                _ => {}
            }
            if radix != 10 {
                self.take(system)?;
                digits = 0;
                raw_len = 0;
            }
        }
        while let Some(c) = self.peek(system)? {
            let d = if c == b'_' {
                self.take(system)?;
                continue;
            } else if c.is_ascii_digit() {
                (c - b'0') as u32
            } else if radix == 16 && (b'a'..=b'f').contains(&c) {
                (c - b'a') as u32 + 10
            } else if radix == 16 && (b'A'..=b'F').contains(&c) {
                (c - b'A') as u32 + 10
            } else {
                break;
            };
            if d >= radix {
                return Err(self.fail(start, &[b"digit out of range for the radix"]));
            }
            self.take(system)?;
            if radix == 10 && raw_len < TOKEN_LIMIT {
                raw[raw_len] = c;
                raw_len += 1;
            }
            if !overflow {
                match value.checked_mul(radix as u128) {
                    Some(v) => match v.checked_add(d as u128) {
                        Some(v) => value = v,
                        None => overflow = true,
                    },
                    None => overflow = true,
                }
            }
            digits += 1;
        }
        if digits == 0 {
            return Err(self.fail(start, &[b"integer literal without digits"]));
        }
        let mut is_float = false;
        if !self.dot && radix == 10 && self.peek(system)? == Some(b'.') {
            let after = self.input.position() + 1;
            if let Ok(Some(c)) = self.input.byte(system, after)
                && c.is_ascii_digit()
            {
                is_float = true;
                self.take(system)?;
                if raw_len < TOKEN_LIMIT {
                    raw[raw_len] = b'.';
                    raw_len += 1;
                }
                while let Some(c) = self.peek(system)? {
                    if c == b'_' {
                        self.take(system)?;
                        continue;
                    }
                    if !c.is_ascii_digit() {
                        break;
                    }
                    self.take(system)?;
                    if raw_len < TOKEN_LIMIT {
                        raw[raw_len] = c;
                        raw_len += 1;
                    }
                }
            }
        }
        if !self.dot
            && radix == 10
            && (self.peek(system)? == Some(b'e') || self.peek(system)? == Some(b'E'))
        {
            is_float = true;
            let e = match self.take(system)? {
                Some(b) => b,
                None => b'e',
            };
            if raw_len < TOKEN_LIMIT {
                raw[raw_len] = e;
                raw_len += 1;
            }
            if (self.peek(system)? == Some(b'+') || self.peek(system)? == Some(b'-'))
                && let Some(s) = self.take(system)?
                && raw_len < TOKEN_LIMIT
            {
                raw[raw_len] = s;
                raw_len += 1;
            }
            let mut exp_digits = 0;
            while let Some(c) = self.peek(system)? {
                if c == b'_' {
                    self.take(system)?;
                    continue;
                }
                if !c.is_ascii_digit() {
                    break;
                }
                self.take(system)?;
                if raw_len < TOKEN_LIMIT {
                    raw[raw_len] = c;
                    raw_len += 1;
                }
                exp_digits += 1;
            }
            if exp_digits == 0 {
                return Err(self.fail(start, &[b"float exponent without digits"]));
            }
        }
        while let Some(c) = self.peek(system)? {
            if !subsequent(c) {
                break;
            }
            self.take(system)?;
            self.put(c, TOKEN_LIMIT)?;
        }
        if self.text() == b"f32" || self.text() == b"f64" {
            if !is_float && raw_len + 2 <= TOKEN_LIMIT {
                raw[raw_len] = b'.';
                raw[raw_len + 1] = b'0';
                raw_len += 2;
            }
            is_float = true;
        }
        if is_float {
            let mut suf = [0u8; 8];
            let sl = self.text_length;
            if sl > 0 && self.text() != b"f32" && self.text() != b"f64" {
                return Err(self.fail(start, &[b"bad number suffix"]));
            }
            if sl > 0 {
                suf[..sl].copy_from_slice(&self.text[..sl]);
            }
            self.text_length = 0;
            let mut i = 0;
            while i < raw_len {
                self.put(raw[i], TOKEN_LIMIT)?;
                i += 1;
            }
            i = 0;
            while i < sl {
                self.put(suf[i], TOKEN_LIMIT)?;
                i += 1;
            }
            self.token.kind = Kind::Float;
            self.token.length = self.position.offset - start.offset;
            return Ok(());
        }
        if overflow {
            return Err(self.fail(start, &[b"integer literal too large"]));
        }
        if self.text_length > 0 {
            let mut ok = false;
            let mut i = 0;
            while i < SUFFIXES.len() {
                if SUFFIXES[i] == self.text() {
                    ok = true;
                }
                i += 1;
            }
            if !ok {
                return Err(self.fail(start, &[b"bad number suffix"]));
            }
        }
        self.token.kind = Kind::Number;
        self.token.value = value;
        self.token.length = self.position.offset - start.offset;
        Ok(())
    }
}
