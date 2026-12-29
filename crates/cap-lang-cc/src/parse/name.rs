// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::lex::kind::Kind;
use crate::lex::token::{NO_NAME, Token, WORD};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Name {
    pub text: [u8; WORD],
    pub length: usize,
    pub index: u32,
    pub given: bool,
    pub token: Token,
}

impl Name {
    pub(crate) fn new() -> Name {
        Name {
            text: [0; WORD],
            length: 0,
            index: NO_NAME,
            given: false,
            token: Token::new(Kind::End),
        }
    }

    pub(crate) fn spelling(&self) -> &[u8] {
        if self.given {
            &self.text[..self.length]
        } else {
            b"_"
        }
    }
}
