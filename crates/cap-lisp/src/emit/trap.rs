// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Trap {
    T01,
    T02,
    T03,
    T04,
    T05,
    T06,
    T07,
    T08,
    T09,
    T11,
}

pub const TRAPS: [Trap; 10] = [
    Trap::T01,
    Trap::T02,
    Trap::T03,
    Trap::T04,
    Trap::T05,
    Trap::T06,
    Trap::T07,
    Trap::T08,
    Trap::T09,
    Trap::T11,
];

impl Trap {
    pub fn number(self) -> u32 {
        let c = self.code();
        (c[1] - b'0') as u32 * 10 + (c[2] - b'0') as u32
    }

    pub fn code(self) -> &'static [u8] {
        match self {
            Trap::T01 => b"T01",
            Trap::T02 => b"T02",
            Trap::T03 => b"T03",
            Trap::T04 => b"T04",
            Trap::T05 => b"T05",
            Trap::T06 => b"T06",
            Trap::T07 => b"T07",
            Trap::T08 => b"T08",
            Trap::T09 => b"T09",
            Trap::T11 => b"T11",
        }
    }

    pub fn parse(code: &[u8]) -> Option<Trap> {
        let mut i = 0;
        while i < TRAPS.len() {
            if TRAPS[i].code() == code {
                return Some(TRAPS[i]);
            }
            i += 1;
        }
        None
    }
}
