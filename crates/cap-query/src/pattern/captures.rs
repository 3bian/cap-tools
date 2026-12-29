// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::word::Word;

use super::CAPTURES;

#[derive(Clone, Copy)]
pub struct Captures {
    pub names: [Word; CAPTURES],
    pub starts: [u64; CAPTURES],
    pub lengths: [u64; CAPTURES],
    pub count: usize,
    pub unit: usize,
}

impl Captures {
    pub(super) fn bind(&mut self, name: &[u8], start: u64, length: u64) -> bool {
        let i = match self.find(name) {
            Some(i) => i,
            None => {
                if self.count == CAPTURES {
                    return false;
                }
                let w = match Word::new(name) {
                    Some(w) => w,
                    None => return false,
                };
                self.names[self.count] = w;
                self.count += 1;
                self.count - 1
            }
        };
        self.starts[i] = start;
        self.lengths[i] = length;
        true
    }

    pub fn find(&self, name: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.count {
            if self.names[i].get() == name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn new() -> Captures {
        Captures {
            names: [Word::empty(); CAPTURES],
            starts: [0; CAPTURES],
            lengths: [0; CAPTURES],
            count: 0,
            unit: 0,
        }
    }
}
