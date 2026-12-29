// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod local_name;

pub use crate::shape::word::local_name::LocalName;

pub const LOCAL: usize = 64;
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

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length as usize]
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
}
