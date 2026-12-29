// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::text_buf::TextBuf;

pub const LINE: usize = 4096;

pub struct Line {
    pub bytes: [u8; LINE],
    pub length: usize,
    pub overflow: bool,
}

impl Line {
    pub fn clear(&mut self) {
        self.length = 0;
        self.overflow = false;
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn new() -> Line {
        Line {
            bytes: [0; LINE],
            length: 0,
            overflow: false,
        }
    }

    pub fn number(&mut self, v: u64) {
        let mut buf = TextBuf::from_parts(&mut self.bytes, self.length);
        if !buf.decimal(v) {
            self.overflow = true;
            return;
        }
        self.length = buf.len();
    }

    pub fn put(&mut self, b: &[u8]) {
        let mut buf = TextBuf::from_parts(&mut self.bytes, self.length);
        if !buf.append(b) {
            self.overflow = true;
            return;
        }
        self.length = buf.len();
    }
}
