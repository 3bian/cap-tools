// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::reason::Reason;

pub const SITES: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Exposure {
    pub reason: [u8; SITES],
    pub called: u32,
    pub moved: u32,
}

impl Exposure {
    pub fn new() -> Exposure {
        Exposure {
            reason: [0; SITES],
            called: 0,
            moved: 0,
        }
    }

    pub fn add(&mut self, site: usize, reason: Reason) {
        if self.reason[site] == 0 {
            self.reason[site] = reason.code();
        }
    }

    pub fn has(&self, site: usize) -> Option<Reason> {
        Reason::from_code(self.reason[site])
    }

    pub fn call(&mut self) {
        let mut s = 0;
        while s < SITES {
            if self.reason[s] != 0 {
                self.called |= 1 << s;
            }
            s += 1;
        }
    }

    pub fn join(&self, other: &Exposure) -> Exposure {
        let mut e = Exposure::new();
        let mut s = 0;
        while s < SITES {
            e.reason[s] = if self.reason[s] != 0 {
                self.reason[s]
            } else {
                other.reason[s]
            };
            s += 1;
        }
        e.called = self.called | other.called;
        e.moved = self.moved | other.moved;
        e
    }
}
