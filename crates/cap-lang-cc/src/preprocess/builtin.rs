// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Builtin {
    BaseFile,
    Counter,
    Date,
    File,
    IncludeLevel,
    Line,
    None,
    Pragma,
    Time,
    Timestamp,
}

pub const NAMES: [(&[u8], Builtin); 9] = [
    (b"__BASE_FILE__", Builtin::BaseFile),
    (b"__COUNTER__", Builtin::Counter),
    (b"__DATE__", Builtin::Date),
    (b"__FILE__", Builtin::File),
    (b"__INCLUDE_LEVEL__", Builtin::IncludeLevel),
    (b"__LINE__", Builtin::Line),
    (b"_Pragma", Builtin::Pragma),
    (b"__TIME__", Builtin::Time),
    (b"__TIMESTAMP__", Builtin::Timestamp),
];

impl Builtin {
    pub fn code(self) -> u8 {
        match self {
            Builtin::None => 0,
            Builtin::BaseFile => 1,
            Builtin::Counter => 2,
            Builtin::Date => 3,
            Builtin::File => 4,
            Builtin::IncludeLevel => 5,
            Builtin::Line => 6,
            Builtin::Pragma => 7,
            Builtin::Time => 8,
            Builtin::Timestamp => 9,
        }
    }

    pub fn of(code: u8) -> Builtin {
        match code {
            1 => Builtin::BaseFile,
            2 => Builtin::Counter,
            3 => Builtin::Date,
            4 => Builtin::File,
            5 => Builtin::IncludeLevel,
            6 => Builtin::Line,
            7 => Builtin::Pragma,
            8 => Builtin::Time,
            9 => Builtin::Timestamp,
            _ => Builtin::None,
        }
    }
}
