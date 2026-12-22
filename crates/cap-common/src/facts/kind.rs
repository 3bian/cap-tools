// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Bool,
    I64,
    Str,
    Sym,
    U32,
    U64,
}

impl Kind {
    pub fn parse(name: &[u8]) -> Option<Kind> {
        match name {
            b"bool" => Some(Kind::Bool),
            b"i64" => Some(Kind::I64),
            b"str" => Some(Kind::Str),
            b"sym" => Some(Kind::Sym),
            b"u32" => Some(Kind::U32),
            b"u64" => Some(Kind::U64),
            _ => None,
        }
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            Kind::Bool => b"bool",
            Kind::I64 => b"i64",
            Kind::Str => b"str",
            Kind::Sym => b"sym",
            Kind::U32 => b"u32",
            Kind::U64 => b"u64",
        }
    }
}
