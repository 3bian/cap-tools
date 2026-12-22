// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const WORD: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Word {
    pub bytes: [u8; WORD],
    pub length: usize,
}

impl Word {
    pub fn empty() -> Word {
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
        w.length = text.len();
        Some(w)
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}
