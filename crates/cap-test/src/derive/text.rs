// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::TEXT;

pub struct Text {
    pub bytes: [u8; TEXT],
    pub length: usize,
    pub bad: bool,
}

impl Text {
    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn join(&mut self, bytes: &[u8], separator: &[u8]) {
        if self.length > 0 && !bytes.is_empty() {
            self.put(separator);
        }
        self.put(bytes);
    }

    pub fn new() -> Text {
        Text {
            bytes: [0; TEXT],
            length: 0,
            bad: false,
        }
    }

    pub fn put(&mut self, bytes: &[u8]) {
        if self.length + bytes.len() > TEXT {
            self.bad = true;
            return;
        }
        self.bytes[self.length..self.length + bytes.len()].copy_from_slice(bytes);
        self.length += bytes.len();
    }
}
