// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::position::Position;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub file: u32,
    pub start: Position,
    pub length: u64,
}

impl Span {
    pub fn new(file: u32, start: Position, length: u64) -> Span {
        Span {
            file,
            start,
            length,
        }
    }

    pub fn join(self, other: Span) -> Span {
        let end = other.start.offset + other.length;
        Span {
            file: self.file,
            start: self.start,
            length: end.saturating_sub(self.start.offset),
        }
    }
}
