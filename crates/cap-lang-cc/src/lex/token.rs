// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::keyword::Keyword;
use super::kind::Kind;

pub const TEXT: usize = 65536;
pub const WORD: usize = 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Token {
    pub kind: Kind,
    pub keyword: Keyword,
    pub c11: bool,
    pub space: bool,
    pub first: bool,
    pub noexpand: bool,
    pub length: usize,
    pub file: u32,
    pub line: u32,
    pub column: u32,
    pub offset: u64,
    pub expansion: u64,
    pub name: u32,
}

pub const NO_NAME: u32 = u32::MAX;

impl Token {
    pub fn new(kind: Kind) -> Token {
        Token {
            kind,
            keyword: Keyword::None,
            c11: false,
            space: false,
            first: false,
            noexpand: false,
            length: 0,
            file: 0,
            line: 0,
            column: 0,
            offset: 0,
            expansion: 0,
            name: NO_NAME,
        }
    }
}
