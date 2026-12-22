// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Quote {
    None,
    Quasiquote,
    Quote,
    Splice,
    Unquote,
    Meta,
}

impl Quote {
    pub fn number(self) -> u8 {
        match self {
            Quote::None => 0,
            Quote::Quasiquote => 1,
            Quote::Quote => 2,
            Quote::Splice => 3,
            Quote::Unquote => 4,
            Quote::Meta => 5,
        }
    }

    pub fn from_number(n: u8) -> Quote {
        match n {
            1 => Quote::Quasiquote,
            2 => Quote::Quote,
            3 => Quote::Splice,
            4 => Quote::Unquote,
            5 => Quote::Meta,
            _ => Quote::None,
        }
    }

    pub fn symbol(self) -> &'static [u8] {
        match self {
            Quote::None => b"",
            Quote::Quasiquote => b"quasiquote",
            Quote::Quote => b"quote",
            Quote::Splice => b"unquote-splicing",
            Quote::Unquote => b"unquote",
            Quote::Meta => b"meta",
        }
    }

    pub fn prefix(self) -> &'static [u8] {
        match self {
            Quote::None => b"",
            Quote::Quasiquote => b"`",
            Quote::Quote => b"'",
            Quote::Splice => b"~@",
            Quote::Unquote => b"~",
            Quote::Meta => b"^",
        }
    }
}
