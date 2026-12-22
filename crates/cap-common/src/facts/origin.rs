// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::source::Source;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Origin {
    pub id: u64,
    pub source: Source,
    pub parent: u64,
    pub file: u64,
    pub start: u64,
    pub end: u64,
}

impl Origin {
    pub fn new(id: u64, source: Source, parent: u64, file: u64, start: u64, end: u64) -> Origin {
        Origin {
            id,
            source,
            parent,
            file,
            start,
            end,
        }
    }
}
