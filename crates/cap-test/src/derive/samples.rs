// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::SAMPLES;

pub struct Samples {
    pub(super) names: [[u8; 32]; SAMPLES],
    pub(super) name_lengths: [usize; SAMPLES],
    pub(super) texts: [[u8; 64]; SAMPLES],
    pub(super) text_lengths: [usize; SAMPLES],
    pub count: usize,
}

impl Samples {
    pub fn add(&mut self, name: &[u8], text: &[u8]) -> bool {
        if self.count == SAMPLES || name.len() > 32 || text.len() > 64 {
            return false;
        }
        self.names[self.count][..name.len()].copy_from_slice(name);
        self.name_lengths[self.count] = name.len();
        self.texts[self.count][..text.len()].copy_from_slice(text);
        self.text_lengths[self.count] = text.len();
        self.count += 1;
        true
    }

    pub fn find(&self, name: &[u8]) -> Option<&[u8]> {
        let mut i = 0;
        while i < self.count {
            if &self.names[i][..self.name_lengths[i]] == name {
                return Some(&self.texts[i][..self.text_lengths[i]]);
            }
            i += 1;
        }
        None
    }

    pub fn new() -> Samples {
        Samples {
            names: [[0; 32]; SAMPLES],
            name_lengths: [0; SAMPLES],
            texts: [[0; 64]; SAMPLES],
            text_lengths: [0; SAMPLES],
            count: 0,
        }
    }
}
