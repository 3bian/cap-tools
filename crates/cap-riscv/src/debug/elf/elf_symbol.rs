// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct ElfSymbol {
    pub address: u64,
    pub size: u64,
    pub at: usize,
}
