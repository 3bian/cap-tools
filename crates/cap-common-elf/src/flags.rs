// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Flags {
    pub bits: u64,
}

impl Flags {
    pub const ALLOC: u64 = 0x2;
    pub const EXCLUDE: u64 = 0x8000_0000;
    pub const EXECUTE: u64 = 0x4;
    pub const GROUP: u64 = 0x200;
    pub const INFO_LINK: u64 = 0x40;
    pub const LINK_ORDER: u64 = 0x80;
    pub const MERGE: u64 = 0x10;
    pub const RETAIN: u64 = 0x20_0000;
    pub const STRINGS: u64 = 0x20;
    pub const TLS: u64 = 0x400;
    pub const WRITE: u64 = 0x1;

    pub fn has(self, bits: u64) -> bool {
        self.bits & bits == bits
    }

    pub fn new(bits: u64) -> Flags {
        Flags { bits }
    }

    pub fn parse(text: &[u8]) -> Option<Flags> {
        let mut bits = 0u64;
        let mut i = 0;
        while i < text.len() {
            bits |= match text[i] {
                b'a' => Flags::ALLOC,
                b'e' => Flags::EXCLUDE,
                b'G' => Flags::GROUP,
                b'M' => Flags::MERGE,
                b'o' => Flags::LINK_ORDER,
                b'R' => Flags::RETAIN,
                b'S' => Flags::STRINGS,
                b'T' => Flags::TLS,
                b'w' => Flags::WRITE,
                b'x' => Flags::EXECUTE,
                _ => return None,
            };
            i += 1;
        }
        Some(Flags { bits })
    }
}
