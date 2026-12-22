// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub token: u64,
    pub string: u64,
    pub nesting: u32,
    pub nodes: u64,
    pub expansion: u32,
}

impl Limits {
    pub fn new() -> Limits {
        Limits {
            token: 1024,
            string: 1024 * 1024,
            nesting: 1024,
            nodes: 16_777_216,
            expansion: 128,
        }
    }

    pub fn minimum() -> Limits {
        Limits {
            token: 1024,
            string: 65_536,
            nesting: 256,
            nodes: 1_048_576,
            expansion: 128,
        }
    }
}
