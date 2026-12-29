// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const EMPTY: ArchiveMember = ArchiveMember {
    name: (0, 0),
    names: 0,
    old: NONE,
    path: (0, 0),
    size: 0,
    symbols: 0,
};
pub const NONE: u64 = u64::MAX;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ArchiveMember {
    pub name: (u32, u32),
    pub names: u64,
    pub old: u64,
    pub path: (u32, u32),
    pub size: u64,
    pub symbols: u64,
}

impl ArchiveMember {
    pub fn empty() -> ArchiveMember {
        EMPTY
    }
}
