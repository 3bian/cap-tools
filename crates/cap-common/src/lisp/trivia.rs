// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Trivia {
    Block,
    Line,
    Skip,
    Space,
}

impl Trivia {
    pub fn number(self) -> u8 {
        match self {
            Trivia::Block => 0,
            Trivia::Line => 1,
            Trivia::Skip => 2,
            Trivia::Space => 3,
        }
    }

    pub fn from_number(n: u8) -> Trivia {
        match n {
            0 => Trivia::Block,
            1 => Trivia::Line,
            2 => Trivia::Skip,
            _ => Trivia::Space,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Trivia::Block => "block",
            Trivia::Line => "line",
            Trivia::Skip => "skip",
            Trivia::Space => "space",
        }
    }
}
