// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::shape::word::Word;

use super::TOKENS;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Tokens {
    pub words: [Word; TOKENS],
    pub count: usize,
}

impl Tokens {
    pub(super) fn add(&mut self, word: &[u8]) -> bool {
        if self.count == TOKENS {
            return false;
        }
        match Word::new(word) {
            Some(w) => {
                self.words[self.count] = w;
                self.count += 1;
                true
            }
            None => false,
        }
    }

    pub fn has(&self, word: &[u8]) -> bool {
        let mut i = 0;
        while i < self.count {
            if self.words[i].get() == word {
                return true;
            }
            i += 1;
        }
        false
    }

    pub const fn new() -> Tokens {
        Tokens {
            words: [Word::empty(); TOKENS],
            count: 0,
        }
    }
}
