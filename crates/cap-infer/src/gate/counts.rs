// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub functions: u64,
    pub proven: u64,
    pub capability: u64,
    pub soft_capability: u64,
    pub temporal_unproven: u64,
    pub spatial_unproven: u64,
    pub raii_unproven: u64,
    pub violations: u64,
}
