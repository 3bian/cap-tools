// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::lisp::error::Error as LispError;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Shape,
    Unknown,
    Lisp(LispError),
}

impl Error {
    pub fn code(self) -> &'static str {
        match self {
            Error::Shape => "Q001",
            Error::Unknown => "Q002",
            Error::Lisp(e) => e.code(),
        }
    }
}
