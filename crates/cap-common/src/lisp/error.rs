// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::window::error::Error as WindowError;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Error {
    CloseWithoutOpen,
    EndInList,
    EndInString,
    EndInBlock,
    BadEscape,
    BadToken,
    UnknownHash,
    OldBoolean,
    OldBytes,
    BadByteArray,
    LoneDot,
    NothingQuoted,
    Limit,
    BadEncoding,
    ByteRange,
    Mismatched,
    Window(WindowError),
}

impl Error {
    pub fn code(self) -> &'static str {
        match self {
            Error::CloseWithoutOpen => "R001",
            Error::EndInList => "R002",
            Error::EndInString => "R003",
            Error::EndInBlock => "R004",
            Error::BadEscape => "R005",
            Error::BadToken => "R006",
            Error::UnknownHash | Error::OldBoolean | Error::OldBytes => "R007",
            Error::BadByteArray => "R006",
            Error::LoneDot => "R008",
            Error::NothingQuoted => "R009",
            Error::Limit => "R010",
            Error::BadEncoding => "R011",
            Error::ByteRange => "R012",
            Error::Mismatched => "R013",
            Error::Window(e) => e.code(),
        }
    }

    pub fn incomplete(self) -> bool {
        self == Error::EndInList || self == Error::EndInString || self == Error::EndInBlock
    }

    pub fn message(self) -> &'static str {
        match self {
            Error::CloseWithoutOpen => "`)` with nothing open",
            Error::EndInList => "end of input inside a list",
            Error::EndInString => "end of input inside a string",
            Error::EndInBlock => "end of input inside `#|`",
            Error::BadEscape => "bad string escape",
            Error::BadToken => "bad token",
            Error::UnknownHash => "unknown `#` form",
            Error::OldBoolean => "`#t` and `#f` are written `true` and `false`",
            Error::OldBytes => "`#u8(...)` is written `(byte-array [...])`",
            Error::BadByteArray => {
                "`byte-array` takes one vector of integers, `(byte-array [1 2 3])`"
            }
            Error::LoneDot => "lone `.`",
            Error::NothingQuoted => "quote or `#;` with nothing after it",
            Error::Limit => "limit exceeded",
            Error::BadEncoding => "bad UTF-8, NUL or byte-order mark",
            Error::ByteRange => "byte value outside 0-255",
            Error::Mismatched => "a closing bracket that does not match its opener",
            Error::Window(_) => "input could not be read",
        }
    }
}
