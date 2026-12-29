// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::Kind;
use super::WORD;

#[derive(Clone, Copy)]
pub struct Token {
    pub kind: Kind,
    pub text: [u8; WORD],
    pub length: usize,
    pub line: u32,
    pub column: u32,
    pub offset: u64,
    pub space_before: bool,
}

impl Token {
    pub fn ident(&self, p: &[u8]) -> bool {
        self.kind == Kind::Ident && self.text() == p
    }

    pub fn punct(&self, p: &[u8]) -> bool {
        self.kind == Kind::Punct && self.text() == p
    }

    pub fn text(&self) -> &[u8] {
        &self.text[..self.length]
    }

    pub(super) fn empty() -> Token {
        Token {
            kind: Kind::Punct,
            text: [0; WORD],
            length: 0,
            line: 0,
            column: 0,
            offset: 0,
            space_before: false,
        }
    }
}
