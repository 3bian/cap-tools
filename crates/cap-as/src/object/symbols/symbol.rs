// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Symbol {
    pub flags: u8,
    pub kind: u8,
    pub section: u16,
    pub pass: u32,
    pub value: u64,
    pub size: u64,
    pub sized: bool,
    pub index: u32,
    pub previous: u64,
    pub string: u32,
    pub alias: u32,
}

impl Symbol {
    pub const fn empty() -> Symbol {
        Symbol {
            flags: 0,
            kind: 0,
            section: 0,
            pass: 0,
            value: 0,
            size: 0,
            sized: false,
            index: 0,
            previous: 0,
            string: 0,
            alias: u32::MAX,
        }
    }

    pub fn has(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }
}
