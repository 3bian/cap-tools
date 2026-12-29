// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Stamp {
    At(u64),
    Count(u64),
    Next,
}

impl Stamp {
    pub fn count(&self) -> Option<u64> {
        match self {
            Stamp::At(count) => Some(*count),
            Stamp::Count(count) => Some(*count),
            Stamp::Next => None,
        }
    }

    pub fn is_to_center(&self) -> bool {
        match self {
            Stamp::Count(_) => false,
            Stamp::At(_) => true,
            Stamp::Next => true,
        }
    }
}
