// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::shape::word::LocalName;
use crate::types::info::{Ty, UNKNOWN};

pub const LOCALS: usize = 512;

pub struct Locals {
    names: [LocalName; LOCALS],
    types: [Ty; LOCALS],
    defs: [u64; LOCALS],
    ghosts: [bool; LOCALS],
    count: usize,
    floor: usize,
}

impl Locals {
    pub fn bind(&mut self, name: &[u8]) -> bool {
        self.bind_typed(name, UNKNOWN)
    }

    pub fn bind_def(&mut self, name: &[u8], ty: Ty, def: u64) -> bool {
        self.bind_full(name, ty, def, false)
    }

    fn bind_full(&mut self, name: &[u8], ty: Ty, def: u64, ghost: bool) -> bool {
        if self.count == LOCALS {
            return false;
        }
        match LocalName::new(name) {
            Some(w) => {
                self.names[self.count] = w;
                self.types[self.count] = ty;
                self.defs[self.count] = def;
                self.ghosts[self.count] = ghost;
                self.count += 1;
                true
            }
            None => false,
        }
    }

    pub fn bind_ghost(&mut self, name: &[u8], ty: Ty, def: u64) -> bool {
        self.bind_full(name, ty, def, true)
    }

    pub fn bind_typed(&mut self, name: &[u8], ty: Ty) -> bool {
        self.bind_def(name, ty, 0)
    }

    pub fn def(&self, name: &[u8]) -> Option<u64> {
        let mut i = self.count;
        while i > self.floor {
            i -= 1;
            if self.names[i].get() == name {
                return Some(self.defs[i]);
            }
        }
        None
    }

    pub fn has(&self, name: &[u8]) -> bool {
        let mut i = self.count;
        while i > self.floor {
            i -= 1;
            if self.names[i].get() == name {
                return true;
            }
        }
        false
    }

    pub fn is_ghost(&self, name: &[u8]) -> bool {
        let mut i = self.count;
        while i > self.floor {
            i -= 1;
            if self.names[i].get() == name {
                return self.ghosts[i];
            }
        }
        false
    }

    pub fn leave(&mut self, mark: usize) {
        self.count = mark;
        if self.floor > mark {
            self.floor = mark;
        }
    }

    pub fn mark(&self) -> usize {
        self.count
    }

    pub fn new() -> Locals {
        Locals {
            names: [LocalName::empty(); LOCALS],
            types: [UNKNOWN; LOCALS],
            defs: [0; LOCALS],
            ghosts: [false; LOCALS],
            count: 0,
            floor: 0,
        }
    }

    pub fn raise_floor(&mut self) -> usize {
        let old = self.floor;
        self.floor = self.count;
        old
    }

    pub fn set_floor(&mut self, floor: usize) {
        self.floor = floor;
    }

    pub fn ty(&self, name: &[u8]) -> Option<Ty> {
        let mut i = self.count;
        while i > self.floor {
            i -= 1;
            if self.names[i].get() == name {
                return Some(self.types[i]);
            }
        }
        None
    }
}
