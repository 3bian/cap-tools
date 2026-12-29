// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    pub checked: u32,
    pub axioms: u32,
    pub rv64_validated: u32,
}

impl Stats {
    pub fn new() -> Stats {
        Stats {
            checked: 0,
            axioms: 0,
            rv64_validated: 0,
        }
    }
}
