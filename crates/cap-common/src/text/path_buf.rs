// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::text_buf::TextBuf;

pub const CAPACITY: usize = 4096;

#[derive(Clone, Copy)]
pub struct PathBuf {
    bytes: [u8; CAPACITY],
    len: usize,
}

impl PathBuf {
    pub fn append(&mut self, part: &[u8]) -> bool {
        let mut buf = TextBuf::from_parts(&mut self.bytes, self.len);
        let ok = buf.append(part);
        self.len = buf.len();
        ok
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    pub fn capacity(&self) -> usize {
        CAPACITY
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn decimal(&mut self, value: u64) -> bool {
        let mut buf = TextBuf::from_parts(&mut self.bytes, self.len);
        let ok = buf.decimal(value);
        self.len = buf.len();
        ok
    }

    pub fn equals(&self, other: &[u8]) -> bool {
        self.as_slice() == other
    }

    pub fn from_slice(text: &[u8]) -> Option<PathBuf> {
        let mut buf = PathBuf::new();
        if buf.append(text) { Some(buf) } else { None }
    }

    pub fn hex(&mut self, prefix: &[u8], value: u64) -> bool {
        let mut buf = TextBuf::from_parts(&mut self.bytes, self.len);
        let ok = buf.hex(prefix, value);
        self.len = buf.len();
        ok
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn join(&mut self, name: &[u8]) -> bool {
        if self.len == 0 || self.bytes[self.len - 1] == b'/' {
            return self.append(name);
        }
        if name.len() >= CAPACITY - self.len {
            return false;
        }
        let _ = self.push(b'/');
        self.append(name)
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn new() -> PathBuf {
        PathBuf {
            bytes: [0; CAPACITY],
            len: 0,
        }
    }

    pub fn push(&mut self, b: u8) -> bool {
        let mut buf = TextBuf::from_parts(&mut self.bytes, self.len);
        let ok = buf.push(b);
        self.len = buf.len();
        ok
    }

    pub fn remaining(&self) -> usize {
        CAPACITY - self.len
    }

    pub fn set(&mut self, text: &[u8]) -> bool {
        let mut buf = TextBuf::from_parts(&mut self.bytes, self.len);
        let ok = buf.set(text);
        self.len = buf.len();
        ok
    }

    pub fn signed(&mut self, value: i64) -> bool {
        let mut buf = TextBuf::from_parts(&mut self.bytes, self.len);
        let ok = buf.signed(value);
        self.len = buf.len();
        ok
    }

    pub fn truncate(&mut self, len: usize) {
        if len < self.len {
            self.len = len;
        }
    }
}
