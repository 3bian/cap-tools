// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::WIDTH;

#[derive(Clone, Copy)]
pub struct Row {
    pub table: u32,
    pub next: u64,
    pub chain: u64,
    pub values: [u64; WIDTH],
}
