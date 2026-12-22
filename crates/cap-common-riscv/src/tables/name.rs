// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const NAME: usize = 24;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Name {
    bytes: [u8; NAME],
    length: u8,
}

impl Name {
    pub const fn empty() -> Name {
        Name {
            bytes: [0; NAME],
            length: 0,
        }
    }

    pub fn new(text: &[u8]) -> Option<Name> {
        if text.len() > NAME {
            return None;
        }
        let mut n = Name::empty();
        n.bytes[..text.len()].copy_from_slice(text);
        n.length = text.len() as u8;
        Some(n)
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length as usize]
    }

    pub fn is_empty(&self) -> bool {
        self.length == 0
    }
}
