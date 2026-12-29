// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Integer {
    pub value: u64,
    pub radix: u32,
    pub unsigned: bool,
    pub longs: u32,
    pub overflow: bool,
}
