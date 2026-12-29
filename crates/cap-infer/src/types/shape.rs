// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Pointer,
    Array,
    Integer,
    Uintcap,
    Record,
    Other,
}

impl Shape {
    pub(super) fn from_number(n: u8) -> Shape {
        match n {
            0 => Shape::Pointer,
            1 => Shape::Array,
            2 => Shape::Integer,
            3 => Shape::Uintcap,
            4 => Shape::Record,
            _ => Shape::Other,
        }
    }

    pub(super) fn number(self) -> u8 {
        match self {
            Shape::Pointer => 0,
            Shape::Array => 1,
            Shape::Integer => 2,
            Shape::Uintcap => 3,
            Shape::Record => 4,
            Shape::Other => 5,
        }
    }
}
