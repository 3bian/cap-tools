// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::compare::Compare;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Condition {
    And,
    Compare(Compare),
    Contains,
    Match,
    Not,
    Or,
}

impl Condition {
    pub fn parse(word: &[u8]) -> Option<Condition> {
        if let Some(c) = Compare::parse(word) {
            return Some(Condition::Compare(c));
        }
        match word {
            b"and" => Some(Condition::And),
            b"or" => Some(Condition::Or),
            b"not" => Some(Condition::Not),
            b"match" => Some(Condition::Match),
            b"contains" => Some(Condition::Contains),
            _ => None,
        }
    }
}
