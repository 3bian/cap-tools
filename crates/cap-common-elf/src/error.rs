// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::window::error::Error as WindowError;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Archive,
    Format,
    Layout,
    Limit,
    Size,
    Truncated,
    Window(WindowError),
}

impl Error {
    pub fn code(self) -> &'static str {
        match self {
            Error::Archive => "C006",
            Error::Format => "C006",
            Error::Layout => "K003",
            Error::Limit => "R010",
            Error::Size => "K003",
            Error::Truncated => "C006",
            Error::Window(e) => e.code(),
        }
    }
}
