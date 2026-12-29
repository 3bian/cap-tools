// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub weight: u64,
    pub secondary_weight: u64,
    pub flag: bool,
}
