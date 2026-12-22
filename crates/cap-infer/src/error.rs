// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::error::Error as FactsError;
use cap_common::lisp::error::Error as LispError;
use cap_common::window::error::Error as WindowError;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Lisp(LispError),
    Facts(FactsError),
    Open,
    Limit(&'static [u8]),
    Shape(&'static [u8]),
}

impl Error {
    pub fn code(self) -> &'static [u8] {
        match self {
            Error::Lisp(e) => e.code().as_bytes(),
            Error::Facts(e) => e.code().as_bytes(),
            Error::Open => b"C006",
            Error::Limit(_) => b"R010",
            Error::Shape(_) => b"E002",
        }
    }

    pub fn detail(self) -> &'static [u8] {
        match self {
            Error::Limit(t) | Error::Shape(t) => t,
            _ => b"",
        }
    }
}

pub fn lisp(e: LispError) -> Error {
    Error::Lisp(e)
}

pub fn window(e: WindowError) -> Error {
    Error::Lisp(LispError::Window(e))
}
