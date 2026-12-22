// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Evicted,
    Pool,
    Ring,
    System(i32),
    Beyond,
}

impl Error {
    pub fn code(self) -> &'static str {
        match self {
            Error::Evicted => "C003",
            Error::Pool => "C002",
            Error::Ring => "C002",
            Error::System(_) => "C006",
            Error::Beyond => "R010",
        }
    }
}
