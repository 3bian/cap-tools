// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    pub start: u64,
    pub cursor: u64,
    pub end: u64,
    pub name: u32,
    pub barrier: bool,
    pub owned: bool,
}
