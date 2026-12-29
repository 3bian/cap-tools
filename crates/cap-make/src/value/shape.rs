// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Boolean,
    Integer,
    Keyword,
    List,
    Map,
    Symbol,
    Text,
    Vector,
}

impl Shape {
    pub fn is_sequence(self) -> bool {
        self == Shape::List || self == Shape::Vector || self == Shape::Map
    }
}
