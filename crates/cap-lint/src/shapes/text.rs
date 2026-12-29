// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::TEXT;

pub struct Text {
    pub bytes: [u8; TEXT],
    pub length: usize,
    pub(super) full: bool,
}

impl Text {
    pub fn get(&self) -> Option<&[u8]> {
        if self.full {
            return None;
        }
        Some(&self.bytes[..self.length])
    }

    pub fn new() -> Text {
        Text {
            bytes: [0; TEXT],
            length: 0,
            full: false,
        }
    }

    pub fn put(&mut self, b: &[u8]) {
        if self.length + b.len() > TEXT {
            self.full = true;
            return;
        }
        self.bytes[self.length..self.length + b.len()].copy_from_slice(b);
        self.length += b.len();
    }
}
