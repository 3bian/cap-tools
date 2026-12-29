// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::position::Position;

use crate::kind::Kind;

#[derive(Clone, Copy)]
pub struct Token {
    pub kind: Kind,
    pub start: Position,
    pub length: u64,
    pub value: u128,
    pub byte: bool,
}

impl Token {
    pub fn new(kind: Kind, start: Position) -> Token {
        Token {
            kind,
            start,
            length: 0,
            value: 0,
            byte: false,
        }
    }
}
