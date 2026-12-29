// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ParseError {
    pub message: &'static [u8],
    pub position: usize,
}

impl ParseError {
    pub fn message(&self) -> &'static [u8] {
        self.message
    }

    pub fn new(position: usize, message: &'static [u8]) -> ParseError {
        ParseError { message, position }
    }

    pub fn position(&self) -> usize {
        self.position
    }
}
