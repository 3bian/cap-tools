// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! A set of extension names, in lower case.

pub const NAME: usize = 32;
pub const EXTENSIONS: usize = 128;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Extensions {
    names: [[u8; NAME]; EXTENSIONS],
    lengths: [u8; EXTENSIONS],
    count: usize,
}

impl Extensions {
    pub fn new() -> Extensions {
        Extensions {
            names: [[0; NAME]; EXTENSIONS],
            lengths: [0; EXTENSIONS],
            count: 0,
        }
    }

    pub fn length(&self) -> usize {
        self.count
    }

    pub fn get(&self, index: usize) -> &[u8] {
        &self.names[index][..self.lengths[index] as usize]
    }

    pub fn has(&self, name: &[u8]) -> bool {
        let mut i = 0;
        while i < self.count {
            if self.get(i) == name {
                return true;
            }
            i += 1;
        }
        false
    }

    /// Adds `name`; false if it does not fit.
    pub fn add(&mut self, name: &[u8]) -> bool {
        if self.has(name) {
            return true;
        }
        if self.count == EXTENSIONS || name.len() > NAME || name.is_empty() {
            return false;
        }
        self.names[self.count][..name.len()].copy_from_slice(name);
        self.lengths[self.count] = name.len() as u8;
        self.count += 1;
        true
    }

    pub fn remove(&mut self, name: &[u8]) {
        let mut i = 0;
        while i < self.count {
            if self.get(i) == name {
                self.count -= 1;
                self.names[i] = self.names[self.count];
                self.lengths[i] = self.lengths[self.count];
                return;
            }
            i += 1;
        }
    }
}
