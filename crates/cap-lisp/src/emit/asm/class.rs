// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Nothing,
    Integer,
    Pair,
    Capability,
    Float,
    Flat,
}

impl Class {
    pub fn parse(word: &[u8]) -> Option<Class> {
        match word {
            b"none" => Some(Class::Nothing),
            b"int" => Some(Class::Integer),
            b"pair" => Some(Class::Pair),
            b"cap" => Some(Class::Capability),
            b"float" => Some(Class::Float),
            b"flat" => Some(Class::Flat),
            _ => None,
        }
    }
}
