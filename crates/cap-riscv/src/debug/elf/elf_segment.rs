// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct ElfSegment {
    pub address: u64,
    pub physical: u64,
    pub start: usize,
    pub file_size: u64,
    pub memory_size: u64,
}

impl ElfSegment {
    pub const EMPTY: ElfSegment = ElfSegment {
        address: 0,
        physical: 0,
        start: 0,
        file_size: 0,
        memory_size: 0,
    };
}
