// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::kind::Kind;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Bool,
    Integer,
    Symbol,
    Text,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Value {
    pub class: Class,
    pub number: i128,
}

impl Value {
    pub fn of(kind: Kind, bits: u64) -> Value {
        match kind {
            Kind::Bool => Value {
                class: Class::Bool,
                number: bits as i128,
            },
            Kind::I64 => Value {
                class: Class::Integer,
                number: bits as i64 as i128,
            },
            Kind::U32 | Kind::U64 => Value {
                class: Class::Integer,
                number: bits as i128,
            },
            Kind::Str => Value {
                class: Class::Text,
                number: bits as i128,
            },
            Kind::Sym => Value {
                class: Class::Symbol,
                number: bits as i128,
            },
        }
    }

    pub fn bits(self) -> u64 {
        self.number as u64
    }

    pub fn textual(self) -> bool {
        self.class == Class::Text || self.class == Class::Symbol
    }

    pub fn kind(self) -> Kind {
        match self.class {
            Class::Bool => Kind::Bool,
            Class::Integer => {
                if self.number < 0 {
                    Kind::I64
                } else {
                    Kind::U64
                }
            }
            Class::Symbol => Kind::Sym,
            Class::Text => Kind::Str,
        }
    }
}
