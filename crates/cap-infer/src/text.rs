// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod name;
pub mod short_name;

use cap_common::text::text_buf::TextBuf;

pub use crate::text::name::Name;
pub use crate::text::short_name::ShortName;

pub const NAME: usize = 260;
pub const SHORT_NAME: usize = 64;
pub const TEXT: usize = 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Text {
    pub bytes: [u8; TEXT],
    pub length: usize,
    pub full: bool,
}

impl Text {
    pub fn clear(&mut self) {
        self.length = 0;
        self.full = false;
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn new() -> Text {
        Text {
            bytes: [0; TEXT],
            length: 0,
            full: false,
        }
    }

    pub fn number(&mut self, v: i64) {
        let mut buf = TextBuf::from_parts(&mut self.bytes, self.length);
        if !buf.signed(v) {
            self.full = true;
        } else {
            self.length = buf.len();
        }
    }

    pub fn put(&mut self, text: &[u8]) {
        let mut buf = TextBuf::from_parts(&mut self.bytes, self.length);
        if !buf.append(text) {
            self.full = true;
        } else {
            self.length = buf.len();
        }
    }

    pub fn string(&mut self, text: &[u8]) {
        self.put(b"\"");
        let mut i = 0;
        while i < text.len() {
            let b = text[i];
            if b == b'"' || b == b'\\' {
                self.put(&[b'\\', b]);
            } else if b == b'\n' {
                self.put(b"\\n");
            } else {
                self.put(&[b]);
            }
            i += 1;
        }
        self.put(b"\"");
    }
}
