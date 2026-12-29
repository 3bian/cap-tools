// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Wrong {
    UsedAfterFree,
    FreedTwice,
    FreedLocal,
    OutOfBounds,
    PastEnd,
}

impl Wrong {
    pub fn name(self) -> &'static [u8] {
        match self {
            Wrong::UsedAfterFree => b"used-after-free",
            Wrong::FreedTwice => b"freed-twice",
            Wrong::FreedLocal => b"freed-local",
            Wrong::OutOfBounds => b"out-of-bounds",
            Wrong::PastEnd => b"past-end",
        }
    }
}
