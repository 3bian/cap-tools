// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const VARS: usize = 128;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Aliases {
    pub mask: [u32; VARS],
    pub must: [u32; VARS],
    pub origin: [u8; VARS],
}

impl Aliases {
    pub fn add(&mut self, v: usize, mask: u32, must: u32, origin: u8) {
        self.mask[v] = mask;
        self.must[v] = must;
        self.origin[v] = origin;
    }

    pub fn get(&self, v: usize) -> (u32, u32, u8) {
        (self.mask[v], self.must[v], self.origin[v])
    }

    pub fn join(&self, other: &Aliases) -> Aliases {
        let mut a = Aliases::new();
        let mut v = 0;
        while v < VARS {
            a.mask[v] = self.mask[v] | other.mask[v];
            a.must[v] = self.must[v] & other.must[v];
            a.origin[v] = if self.origin[v] != 0 {
                self.origin[v]
            } else {
                other.origin[v]
            };
            v += 1;
        }
        a
    }

    pub fn new() -> Aliases {
        Aliases {
            mask: [0; VARS],
            must: [0; VARS],
            origin: [0; VARS],
        }
    }
}
