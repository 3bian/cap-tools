// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SemKeyword {
    Ecall,
    Ebreak,
    Cap,
    Int,
}

impl SemKeyword {
    pub fn name(self) -> &'static [u8] {
        match self {
            SemKeyword::Ecall => b":ecall",
            SemKeyword::Ebreak => b":ebreak",
            SemKeyword::Cap => b":cap",
            SemKeyword::Int => b":int",
        }
    }

    pub fn parse(text: &[u8]) -> Option<SemKeyword> {
        match text {
            b":ecall" => Some(SemKeyword::Ecall),
            b":ebreak" => Some(SemKeyword::Ebreak),
            b":cap" => Some(SemKeyword::Cap),
            b":int" => Some(SemKeyword::Int),
            _ => None,
        }
    }
}
