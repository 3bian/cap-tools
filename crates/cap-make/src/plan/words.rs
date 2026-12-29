// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::path::concat;
use crate::value::PATH;

const BYTES: usize = 65536;
const WORDS: usize = 1024;

#[derive(Clone, Copy)]
pub struct Words {
    bytes: [u8; BYTES],
    ends: [u32; WORDS],
    count: usize,
}

impl Words {
    pub const BLANK: Words = Words {
        bytes: [0; BYTES],
        ends: [0; WORDS],
        count: 0,
    };

    pub fn add(&mut self, word: &[u8]) -> bool {
        let start = if self.count == 0 {
            0
        } else {
            self.ends[self.count - 1] as usize
        };
        if self.count == WORDS || start + word.len() > BYTES {
            return false;
        }
        self.bytes[start..start + word.len()].copy_from_slice(word);
        self.ends[self.count] = (start + word.len()) as u32;
        self.count += 1;
        true
    }

    pub fn add_joined(&mut self, prefix: &[u8], word: &[u8]) -> bool {
        let mut b = [0u8; PATH + 8];
        match concat(&[prefix, word], &mut b) {
            Some(n) => self.add(&b[..n]),
            None => false,
        }
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn get(&self, i: usize) -> &[u8] {
        let start = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        &self.bytes[start..self.ends[i] as usize]
    }
}
