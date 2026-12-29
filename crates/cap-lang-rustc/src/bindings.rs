// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::name_buf::{CAPACITY as NAME_CAPACITY, NameBuf};
use cap_common::text::word_buf::WordBuf;

use crate::tys::{datum_end, space};

pub const ARGUMENT: usize = NAME_CAPACITY;
pub const PARAMETERS: usize = 8;

#[derive(Clone, Copy)]
pub struct Bindings {
    pub names: [WordBuf; PARAMETERS],
    pub values: [NameBuf; PARAMETERS],
    pub bound: [bool; PARAMETERS],
    pub count: usize,
}

impl Bindings {
    pub fn bind(&mut self, k: usize, value: &[u8]) -> bool {
        if self.bound[k] {
            return self.values[k].equals(value);
        }
        if !self.values[k].set(value) {
            return false;
        }
        self.bound[k] = true;
        true
    }

    pub fn find(&self, word: &[u8]) -> Option<usize> {
        let mut k = 0;
        while k < self.count {
            if self.names[k].equals(word) {
                return Some(k);
            }
            k += 1;
        }
        None
    }

    pub fn name(&self, k: usize) -> &[u8] {
        self.names[k].as_slice()
    }

    pub fn of(names: &[u8]) -> Bindings {
        let mut b = Bindings {
            names: [WordBuf::new(); PARAMETERS],
            values: [NameBuf::new(); PARAMETERS],
            bound: [false; PARAMETERS],
            count: 0,
        };
        let mut i = 0;
        while i < names.len() && b.count < PARAMETERS {
            while i < names.len() && space(names[i]) {
                i += 1;
            }
            let end = datum_end(names, i);
            if end > i && b.names[b.count].set(&names[i..end]) {
                b.count += 1;
            }
            i = if end > i { end } else { i + 1 };
        }
        b
    }

    pub fn unbound(&self) -> Option<usize> {
        let mut k = 0;
        while k < self.count {
            if !self.bound[k] {
                return Some(k);
            }
            k += 1;
        }
        None
    }

    pub fn value(&self, k: usize) -> &[u8] {
        self.values[k].as_slice()
    }
}
