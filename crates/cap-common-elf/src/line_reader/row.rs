// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub address: u64,
    pub end_sequence: bool,
    pub file: u32,
    pub line: u64,
    pub statement: bool,
}

impl Row {
    pub fn new() -> Row {
        Row {
            address: 0,
            end_sequence: false,
            file: 0,
            line: 0,
            statement: false,
        }
    }
}
