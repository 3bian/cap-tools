// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct LineRow {
    pub address: u64,
    pub end_sequence: bool,
    pub file: u32,
    pub line: u64,
    pub statement: bool,
}
