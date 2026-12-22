// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const WORDS: usize = 4096;
pub const BYTES: usize = 262144;

pub struct Words {
    bytes: [u8; BYTES],
    used: usize,
    starts: [u32; WORDS],
    lengths: [u32; WORDS],
    count: usize,
}

impl Words {
    pub fn new() -> Words {
        Words {
            bytes: [0; BYTES],
            used: 0,
            starts: [0; WORDS],
            lengths: [0; WORDS],
            count: 0,
        }
    }

    pub fn add(&mut self, word: &[u8]) -> bool {
        if self.count == WORDS || self.used + word.len() > BYTES {
            return false;
        }
        self.bytes[self.used..self.used + word.len()].copy_from_slice(word);
        self.starts[self.count] = self.used as u32;
        self.lengths[self.count] = word.len() as u32;
        self.used += word.len();
        self.count += 1;
        true
    }

    pub fn add_joined(&mut self, parts: &[&[u8]]) -> bool {
        if self.count == WORDS {
            return false;
        }
        let start = self.used;
        let mut k = 0;
        while k < parts.len() {
            let p = parts[k];
            if self.used + p.len() > BYTES {
                self.used = start;
                return false;
            }
            self.bytes[self.used..self.used + p.len()].copy_from_slice(p);
            self.used += p.len();
            k += 1;
        }
        self.starts[self.count] = start as u32;
        self.lengths[self.count] = (self.used - start) as u32;
        self.count += 1;
        true
    }

    pub fn get(&self, index: usize) -> &[u8] {
        if index >= self.count {
            return b"";
        }
        let s = self.starts[index] as usize;
        &self.bytes[s..s + self.lengths[index] as usize]
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn truncate(&mut self, count: usize) {
        if count < self.count {
            self.count = count;
            self.used = if count == 0 {
                0
            } else {
                (self.starts[count - 1] + self.lengths[count - 1]) as usize
            };
        }
    }
}
