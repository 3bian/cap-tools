// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::number::{decimal, hex, signed};

pub struct TextBuf<'a> {
    bytes: &'a mut [u8],
    len: usize,
}

impl<'a> TextBuf<'a> {
    pub fn append(&mut self, part: &[u8]) -> bool {
        if part.len() > self.bytes.len() - self.len {
            return false;
        }
        self.bytes[self.len..self.len + part.len()].copy_from_slice(part);
        self.len += part.len();
        true
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    pub fn capacity(&self) -> usize {
        self.bytes.len()
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn decimal(&mut self, value: u64) -> bool {
        let mut digits = [0u8; 20];
        let n = decimal(value, &mut digits);
        self.append(&digits[..n])
    }

    pub fn equals(&self, other: &[u8]) -> bool {
        self.as_slice() == other
    }

    pub fn from_parts(bytes: &'a mut [u8], len: usize) -> TextBuf<'a> {
        let clamped = if len > bytes.len() { bytes.len() } else { len };
        TextBuf {
            bytes,
            len: clamped,
        }
    }

    pub fn hex(&mut self, prefix: &[u8], value: u64) -> bool {
        let mut digits = [0u8; 16];
        let n = hex(value, b"", &mut digits);
        if prefix.len() > self.remaining() || n > self.remaining() - prefix.len() {
            return false;
        }
        let _ = self.append(prefix);
        self.append(&digits[..n])
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn new(bytes: &'a mut [u8]) -> TextBuf<'a> {
        TextBuf { bytes, len: 0 }
    }

    pub fn push(&mut self, b: u8) -> bool {
        if self.len >= self.bytes.len() {
            return false;
        }
        self.bytes[self.len] = b;
        self.len += 1;
        true
    }

    pub fn remaining(&self) -> usize {
        self.bytes.len() - self.len
    }

    pub fn set(&mut self, text: &[u8]) -> bool {
        self.clear();
        self.append(text)
    }

    pub fn signed(&mut self, value: i64) -> bool {
        let mut digits = [0u8; 21];
        let n = signed(value, &mut digits);
        self.append(&digits[..n])
    }

    pub fn truncate(&mut self, len: usize) {
        if len < self.len {
            self.len = len;
        }
    }
}
