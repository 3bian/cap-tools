// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct ByteStream<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> ByteStream<'a> {
    pub fn advance(&mut self, n: usize) -> usize {
        let left = self.bytes.len() - self.at;
        let step = if n < left { n } else { left };
        self.at += step;
        step
    }

    pub fn bytes(&self) -> &'a [u8] {
        self.bytes
    }

    pub fn eat(&mut self, lit: &[u8]) -> bool {
        if !self.starts_with(lit) {
            return false;
        }
        self.at += lit.len();
        true
    }

    pub fn eat_byte(&mut self, b: u8) -> bool {
        if self.at < self.bytes.len() && self.bytes[self.at] == b {
            self.at += 1;
            return true;
        }
        false
    }

    pub fn expect(&mut self, lit: &[u8]) -> Result<(), usize> {
        if self.eat(lit) {
            Ok(())
        } else {
            Err(self.at)
        }
    }

    pub fn is_empty(&self) -> bool {
        self.at >= self.bytes.len()
    }

    pub fn new(bytes: &'a [u8]) -> ByteStream<'a> {
        ByteStream { bytes, at: 0 }
    }

    pub fn next(&mut self) -> Option<u8> {
        if self.at >= self.bytes.len() {
            return None;
        }
        let b = self.bytes[self.at];
        self.at += 1;
        Some(b)
    }

    pub fn offset(&self) -> usize {
        self.at
    }

    pub fn peek(&self) -> Option<u8> {
        if self.at < self.bytes.len() {
            Some(self.bytes[self.at])
        } else {
            None
        }
    }

    pub fn peek_at(&self, lookahead: usize) -> Option<u8> {
        let left = self.bytes.len() - self.at;
        if lookahead < left {
            Some(self.bytes[self.at + lookahead])
        } else {
            None
        }
    }

    pub fn remaining(&self) -> &'a [u8] {
        &self.bytes[self.at..]
    }

    pub fn remaining_len(&self) -> usize {
        self.bytes.len() - self.at
    }

    pub fn skip_ascii_ws(&mut self) {
        while self.at < self.bytes.len() && self.bytes[self.at].is_ascii_whitespace() {
            self.at += 1;
        }
    }

    pub fn skip_while(&mut self, pred: fn(u8) -> bool) {
        while self.at < self.bytes.len() && pred(self.bytes[self.at]) {
            self.at += 1;
        }
    }

    pub fn slice_from(&self, start: usize) -> &'a [u8] {
        if start <= self.at {
            &self.bytes[start..self.at]
        } else {
            b""
        }
    }

    pub fn starts_with(&self, lit: &[u8]) -> bool {
        if lit.len() > self.bytes.len() - self.at {
            return false;
        }
        let mut i = 0;
        while i < lit.len() {
            if self.bytes[self.at + i] != lit[i] {
                return false;
            }
            i += 1;
        }
        true
    }

    pub fn take_n(&mut self, n: usize) -> Option<&'a [u8]> {
        if n > self.bytes.len() - self.at {
            return None;
        }
        let start = self.at;
        self.at += n;
        Some(&self.bytes[start..self.at])
    }

    pub fn take_while(&mut self, pred: fn(u8) -> bool) -> &'a [u8] {
        let start = self.at;
        self.skip_while(pred);
        &self.bytes[start..self.at]
    }

    pub fn u64_decimal(&mut self) -> Option<u64> {
        let start = self.at;
        let mut value = 0u64;
        let mut count = 0usize;
        while self.at < self.bytes.len() && self.bytes[self.at].is_ascii_digit() {
            let digit = (self.bytes[self.at] - b'0') as u64;
            value = match value.checked_mul(10) {
                Some(v) => match v.checked_add(digit) {
                    Some(v2) => v2,
                    None => {
                        self.at = start;
                        return None;
                    }
                },
                None => {
                    self.at = start;
                    return None;
                }
            };
            self.at += 1;
            count += 1;
        }
        if count == 0 {
            return None;
        }
        Some(value)
    }

    pub fn u64_hex(&mut self) -> Option<u64> {
        let start = self.at;
        let mut value = 0u64;
        let mut count = 0usize;
        while self.at < self.bytes.len() {
            let digit = match hex_digit(self.bytes[self.at]) {
                Some(d) => d,
                None => break,
            };
            if value > 0x0fff_ffff_ffff_ffffu64 {
                self.at = start;
                return None;
            }
            value = (value << 4) | digit;
            self.at += 1;
            count += 1;
        }
        if count == 0 {
            return None;
        }
        Some(value)
    }
}

fn hex_digit(b: u8) -> Option<u64> {
    if b >= b'0' && b <= b'9' {
        Some((b - b'0') as u64)
    } else if b >= b'a' && b <= b'f' {
        Some((b - b'a' + 10) as u64)
    } else if b >= b'A' && b <= b'F' {
        Some((b - b'A' + 10) as u64)
    } else {
        None
    }
}
