// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

const MAX_WORDS: usize = 128;
const WORD_BYTES: usize = 16384;

pub struct Words {
    data: [u8; WORD_BYTES],
    starts: [usize; MAX_WORDS],
    lengths: [usize; MAX_WORDS],
    used: usize,
    count: usize,
}

impl Words {
    pub fn add(&mut self, word: &[u8]) -> bool {
        if self.count >= MAX_WORDS || self.used + word.len() > WORD_BYTES {
            return false;
        }
        self.starts[self.count] = self.used;
        self.lengths[self.count] = word.len();
        self.data[self.used..self.used + word.len()].copy_from_slice(word);
        self.used += word.len();
        self.count += 1;
        true
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn get(&self, index: usize) -> &[u8] {
        let s = self.starts[index];
        let n = self.lengths[index];
        &self.data[s..s + n]
    }

    pub fn new() -> Words {
        Words {
            data: [0; WORD_BYTES],
            starts: [0; MAX_WORDS],
            lengths: [0; MAX_WORDS],
            used: 0,
            count: 0,
        }
    }
}
