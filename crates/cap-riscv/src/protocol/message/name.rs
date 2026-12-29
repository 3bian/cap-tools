// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::NAME_LIMIT;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Name {
    pub bytes: [u8; NAME_LIMIT],
    pub length: u8,
}

impl Name {
    pub const EMPTY: Name = Name {
        bytes: [0; NAME_LIMIT],
        length: 0,
    };

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.length as usize]
    }

    pub fn is(&self, text: &[u8]) -> bool {
        self.as_bytes() == text
    }

    pub fn new(text: &[u8]) -> Name {
        let mut name = Name {
            bytes: [0; NAME_LIMIT],
            length: 0,
        };
        let mut index = 0;
        while index < text.len() && index < NAME_LIMIT {
            name.bytes[index] = text[index];
            index += 1;
        }
        name.length = index as u8;
        name
    }
}
