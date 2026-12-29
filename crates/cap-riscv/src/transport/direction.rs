// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Direction {
    In,
    InOut,
    None,
    Out,
}

impl Direction {
    pub fn reads(&self) -> bool {
        *self == Direction::In || *self == Direction::InOut
    }

    pub fn writes(&self) -> bool {
        *self == Direction::InOut || *self == Direction::Out
    }
}
