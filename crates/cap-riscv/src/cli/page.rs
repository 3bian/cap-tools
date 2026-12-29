// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::PAGE;

pub struct Page {
    pub(super) bytes: [u8; PAGE],
    pub(super) length: usize,
    pub(super) overflowed: bool,
}

impl Page {
    pub fn add(&mut self, text: &[u8]) {
        let mut index = 0;
        while index < text.len() {
            if self.length >= PAGE {
                self.overflowed = true;
                return;
            }
            self.bytes[self.length] = text[index];
            self.length += 1;
            index += 1;
        }
    }

    pub fn byte(&mut self, byte: u8) {
        self.add(&[byte]);
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn new() -> Page {
        Page {
            bytes: [0; PAGE],
            length: 0,
            overflowed: false,
        }
    }

    pub fn overflowed(&self) -> bool {
        self.overflowed
    }

    pub fn spaces(&mut self, count: usize) {
        let mut index = 0;
        while index < count {
            self.byte(b' ');
            index += 1;
        }
    }
}
