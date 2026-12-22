// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Compare {
    Eq,
    Ge,
    Gt,
    Le,
    Lt,
    Ne,
}

impl Compare {
    pub fn parse(word: &[u8]) -> Option<Compare> {
        match word {
            b"eq" => Some(Compare::Eq),
            b"ne" => Some(Compare::Ne),
            b"lt" => Some(Compare::Lt),
            b"le" => Some(Compare::Le),
            b"gt" => Some(Compare::Gt),
            b"ge" => Some(Compare::Ge),
            _ => None,
        }
    }

    pub fn holds(self, order: i32) -> bool {
        match self {
            Compare::Eq => order == 0,
            Compare::Ne => order != 0,
            Compare::Lt => order < 0,
            Compare::Le => order <= 0,
            Compare::Gt => order > 0,
            Compare::Ge => order >= 0,
        }
    }
}
