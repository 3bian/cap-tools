// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lease {
    Read,
    Write,
}

impl Lease {
    pub fn number(self) -> u8 {
        match self {
            Lease::Read => 1,
            Lease::Write => 2,
        }
    }

    pub fn from_number(n: u8) -> Lease {
        if n == 2 { Lease::Write } else { Lease::Read }
    }

    pub fn conflicts(self, other: Lease) -> bool {
        self == Lease::Write || other == Lease::Write
    }
}
