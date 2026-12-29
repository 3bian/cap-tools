// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::number;

use super::DESCRIPTION;

pub struct Buffer {
    bytes: [u8; DESCRIPTION],
    length: usize,
}

impl Buffer {
    pub fn add(&mut self, text: &[u8]) {
        let room = DESCRIPTION - self.length;
        let count = if text.len() < room { text.len() } else { room };
        self.bytes[self.length..self.length + count].copy_from_slice(&text[..count]);
        self.length += count;
    }

    pub fn byte(&mut self, byte: u8) {
        if self.length < DESCRIPTION {
            self.bytes[self.length] = byte;
            self.length += 1;
        }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn decimal(&mut self, value: u64) {
        let mut digits = [0u8; 20];
        let count = number::decimal(value, &mut digits);
        self.add(&digits[..count]);
    }

    pub fn len(&self) -> usize {
        self.length
    }

    pub fn new() -> Buffer {
        Buffer {
            bytes: [0; DESCRIPTION],
            length: 0,
        }
    }
}
