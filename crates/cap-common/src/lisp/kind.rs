// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Boolean,
    Bytes,
    Character,
    Decimal,
    Integer,
    List,
    Text,
    Symbol,
}

impl Kind {
    pub fn number(self) -> u8 {
        match self {
            Kind::Boolean => 0,
            Kind::Bytes => 1,
            Kind::Character => 2,
            Kind::Decimal => 3,
            Kind::Integer => 4,
            Kind::List => 5,
            Kind::Text => 6,
            Kind::Symbol => 7,
        }
    }

    pub fn from_number(n: u8) -> Kind {
        match n {
            0 => Kind::Boolean,
            1 => Kind::Bytes,
            2 => Kind::Character,
            3 => Kind::Decimal,
            4 => Kind::Integer,
            5 => Kind::List,
            6 => Kind::Text,
            _ => Kind::Symbol,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Boolean => "boolean",
            Kind::Bytes => "bytes",
            Kind::Character => "character",
            Kind::Decimal => "decimal",
            Kind::Integer => "integer",
            Kind::List => "list",
            Kind::Text => "string",
            Kind::Symbol => "symbol",
        }
    }
}
