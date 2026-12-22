// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const WORD: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Word {
    bytes: [u8; WORD],
    length: u8,
}

impl Word {
    pub const fn empty() -> Word {
        Word {
            bytes: [0; WORD],
            length: 0,
        }
    }

    pub fn new(text: &[u8]) -> Option<Word> {
        if text.len() > WORD {
            return None;
        }
        let mut w = Word::empty();
        w.bytes[..text.len()].copy_from_slice(text);
        w.length = text.len() as u8;
        Some(w)
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length as usize]
    }
}

pub const LOCAL: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LocalName {
    bytes: [u8; LOCAL],
    length: u8,
}

impl LocalName {
    pub const fn empty() -> LocalName {
        LocalName {
            bytes: [0; LOCAL],
            length: 0,
        }
    }

    pub fn new(text: &[u8]) -> Option<LocalName> {
        if text.len() > LOCAL {
            return None;
        }
        let mut w = LocalName::empty();
        w.bytes[..text.len()].copy_from_slice(text);
        w.length = text.len() as u8;
        Some(w)
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length as usize]
    }
}
