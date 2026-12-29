// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Bracket {
    Round,
    Square,
    Curly,
}

impl Bracket {
    pub fn close(self) -> u8 {
        match self {
            Bracket::Round => b')',
            Bracket::Square => b']',
            Bracket::Curly => b'}',
        }
    }

    pub fn from_number(n: u8) -> Bracket {
        match n {
            1 => Bracket::Square,
            2 => Bracket::Curly,
            _ => Bracket::Round,
        }
    }

    pub fn number(self) -> u8 {
        match self {
            Bracket::Round => 0,
            Bracket::Square => 1,
            Bracket::Curly => 2,
        }
    }

    pub fn open(self) -> u8 {
        match self {
            Bracket::Round => b'(',
            Bracket::Square => b'[',
            Bracket::Curly => b'{',
        }
    }
}
