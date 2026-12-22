// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::number::decimal_wide;

pub const KEY: usize = 512;

pub struct Key {
    bytes: [u8; KEY],
    length: usize,
    pub overflow: bool,
}

impl Key {
    pub const fn new() -> Key {
        Key {
            bytes: [0; KEY],
            length: 0,
            overflow: false,
        }
    }

    pub fn put(&mut self, text: &[u8]) -> &mut Key {
        let mut i = 0;
        while i < text.len() {
            if self.length == KEY {
                self.overflow = true;
                return self;
            }
            self.bytes[self.length] = text[i];
            self.length += 1;
            i += 1;
        }
        self
    }

    pub fn number(&mut self, value: u128, negative: bool) -> &mut Key {
        let mut digits = [0u8; 39];
        let n = decimal_wide(value, &mut digits);
        if negative {
            self.put(b"-");
        }
        self.put(&digits[..n])
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}
