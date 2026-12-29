// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::number::decimal;

use super::DIGITS_LOWER;
use super::DIGITS_UPPER;
use super::TEXT_BYTES;

#[derive(Clone, Copy)]
pub struct Text {
    pub(super) bytes: [u8; TEXT_BYTES],
    pub(super) length: usize,
}

impl Text {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn clear(&mut self) {
        self.length = 0;
    }

    pub fn flag(&mut self, set: bool, letter: u8) {
        if set {
            self.push(letter);
        } else {
            self.push(b'-');
        }
    }

    pub fn hex(&mut self, value: u64, minimum: usize) {
        self.hex_digits(u128::from(value), minimum, DIGITS_UPPER);
    }

    pub fn hex_lower(&mut self, value: u128) {
        self.hex_digits(value, 0, DIGITS_LOWER);
    }

    pub fn letters(&mut self, set: bool, text: &[u8]) {
        if set {
            self.text(text);
        }
    }

    pub fn new() -> Text {
        Text {
            bytes: [0; TEXT_BYTES],
            length: 0,
        }
    }

    pub fn number(&mut self, value: u64) {
        let mut digits = [0u8; 20];
        let n = decimal(value, &mut digits);
        self.text(&digits[..n]);
    }

    pub fn text(&mut self, text: &[u8]) {
        let mut i = 0;
        while i < text.len() {
            self.push(text[i]);
            i += 1;
        }
    }

    pub(super) fn hex_digits(&mut self, value: u128, minimum: usize, table: &[u8; 16]) {
        self.text(b"0x");
        let mut digits = [0u8; 32];
        let mut count = 0;
        let mut rest = value;
        while count < minimum || count == 0 || rest != 0 {
            digits[count] = table[(rest & 15) as usize];
            rest >>= 4;
            count += 1;
        }
        while count > 0 {
            count -= 1;
            self.push(digits[count]);
        }
    }

    pub(super) fn push(&mut self, byte: u8) {
        if self.length < TEXT_BYTES {
            self.bytes[self.length] = byte;
            self.length += 1;
        }
    }
}
