// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::words::copy;
use super::LABEL;

#[derive(Clone, Copy)]
pub struct Label {
    pub bytes: [u8; LABEL],
    pub length: usize,
}

impl Label {
    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn new() -> Label {
        Label {
            bytes: [0; LABEL],
            length: 0,
        }
    }

    pub fn of(text: &[u8]) -> Label {
        let mut l = Label::new();
        l.length = copy(&mut l.bytes, text);
        l
    }
}
