// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct File {
    pub index: u32,
}

impl File {
    pub const INPUT: File = File { index: 0 };
    pub const OUTPUT: File = File { index: 1 };
    pub const ERROR: File = File { index: 2 };

    pub fn new(index: u32) -> File {
        File { index }
    }
}
