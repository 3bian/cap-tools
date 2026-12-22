// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::parse::dialect::Dialect;

pub fn foreign(word: &[u8]) -> bool {
    not_covered(word).is_some()
}

pub fn not_covered(_word: &[u8]) -> Option<&'static [u8]> {
    None
}

pub static DIALECTS: [Dialect; 2] = [
    Dialect {
        name: b"c++23",
        version: b"202302L",
        c11: true,
        gnu: false,
        foreign,
        cpp: true,
    },
    Dialect {
        name: b"gnu++23",
        version: b"202302L",
        c11: true,
        gnu: true,
        foreign,
        cpp: true,
    },
];

pub const DEFAULT: usize = 0;
