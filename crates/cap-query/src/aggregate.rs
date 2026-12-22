// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Aggregate {
    Count,
    Max,
    Min,
    Sum,
}

impl Aggregate {
    pub fn parse(word: &[u8]) -> Option<Aggregate> {
        match word {
            b"count" => Some(Aggregate::Count),
            b"sum" => Some(Aggregate::Sum),
            b"min" => Some(Aggregate::Min),
            b"max" => Some(Aggregate::Max),
            _ => None,
        }
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            Aggregate::Count => b"count",
            Aggregate::Max => b"max",
            Aggregate::Min => b"min",
            Aggregate::Sum => b"sum",
        }
    }
}
