// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn is_empty(&self) -> bool {
        self.start >= self.end
    }

    pub fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    pub fn new(start: usize, end: usize) -> Span {
        Span { start, end }
    }

    pub fn slice<'a>(&self, bytes: &'a [u8]) -> &'a [u8] {
        if self.start <= self.end && self.end <= bytes.len() {
            &bytes[self.start..self.end]
        } else {
            b""
        }
    }
}
