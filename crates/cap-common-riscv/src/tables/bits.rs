// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const FIELDS: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Field {
    pub hi: u8,
    pub lo: u8,
    pub vhi: u8,
    pub vlo: u8,
}

#[derive(Clone, Copy)]
pub struct Bits {
    pub fields: [Field; FIELDS],
    pub count: usize,
}

impl Bits {
    pub const fn new() -> Bits {
        Bits {
            fields: [Field {
                hi: 0,
                lo: 0,
                vhi: 0,
                vlo: 0,
            }; FIELDS],
            count: 0,
        }
    }

    pub fn add(&mut self, field: Field) -> bool {
        if self.count == FIELDS {
            return false;
        }
        self.fields[self.count] = field;
        self.count += 1;
        true
    }

    pub fn mask(&self) -> u32 {
        let mut m = 0u32;
        let mut i = 0;
        while i < self.count {
            let f = self.fields[i];
            let width = (f.hi - f.lo + 1) as u32;
            let ones = if width >= 32 {
                u32::MAX
            } else {
                (1u32 << width) - 1
            };
            m |= ones << f.lo;
            i += 1;
        }
        m
    }

    pub fn get(&self, word: u32) -> u64 {
        let mut v = 0u64;
        let mut i = 0;
        while i < self.count {
            let f = self.fields[i];
            let width = (f.hi - f.lo + 1) as u32;
            let ones = if width >= 32 {
                u32::MAX
            } else {
                (1u32 << width) - 1
            };
            v |= (((word >> f.lo) & ones) as u64) << f.vlo;
            i += 1;
        }
        v
    }

    pub fn set(&self, word: u32, value: u64) -> u32 {
        let mut w = word;
        let mut i = 0;
        while i < self.count {
            let f = self.fields[i];
            let width = (f.hi - f.lo + 1) as u32;
            let ones = if width >= 32 {
                u32::MAX
            } else {
                (1u32 << width) - 1
            };
            w = (w & !(ones << f.lo)) | ((((value >> f.vlo) as u32) & ones) << f.lo);
            i += 1;
        }
        w
    }
}
