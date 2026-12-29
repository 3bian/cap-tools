// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

const BYTES: usize = 2048;
const ITEMS: usize = 64;

#[derive(Clone, Copy)]
pub struct List {
    bytes: [u8; BYTES],
    count: usize,
    ends: [usize; ITEMS],
}

impl List {
    pub fn add(&mut self, word: &[u8]) -> bool {
        let start = self.end_of_last();
        if self.count == self.ends.len() || start + word.len() > self.bytes.len() {
            return false;
        }
        self.bytes[start..start + word.len()].copy_from_slice(word);
        self.ends[self.count] = start + word.len();
        self.count += 1;
        true
    }

    pub fn count(&self) -> usize {
        self.count
    }

    fn end_of_last(&self) -> usize {
        if self.count == 0 {
            0
        } else {
            self.ends[self.count - 1]
        }
    }

    pub fn get(&self, i: usize) -> &[u8] {
        let start = if i == 0 { 0 } else { self.ends[i - 1] };
        &self.bytes[start..self.ends[i]]
    }

    pub fn new() -> List {
        List {
            bytes: [0; BYTES],
            count: 0,
            ends: [0; ITEMS],
        }
    }

    pub fn set_last(&mut self, word: &[u8]) -> bool {
        if self.count == 0 {
            return false;
        }
        self.count -= 1;
        self.add(word)
    }
}
