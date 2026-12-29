// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::Number;
use super::PHRASE;
use super::append;

#[derive(Clone, Copy)]
pub struct Phrase {
    pub(super) bytes: [u8; PHRASE],
    pub(super) length: usize,
}

impl Phrase {
    pub fn add(&mut self, text: &[u8]) {
        append(&mut self.bytes, &mut self.length, text);
    }

    pub fn byte(&mut self, byte: u8) {
        append(&mut self.bytes, &mut self.length, &[byte]);
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn clear(&mut self) {
        self.length = 0;
    }

    pub fn decimal(&mut self, value: u64) {
        self.add(Number::of(value).bytes());
    }

    pub fn hex(&mut self, value: u64) {
        self.add(Number::of_hex(value).bytes());
    }

    pub fn new() -> Phrase {
        Phrase {
            bytes: [0; PHRASE],
            length: 0,
        }
    }

    pub fn of(parts: &[&[u8]]) -> Phrase {
        let mut phrase = Phrase::new();
        let mut index = 0;
        while index < parts.len() {
            phrase.add(parts[index]);
            index += 1;
        }
        phrase
    }
}
