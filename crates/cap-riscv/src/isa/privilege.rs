// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Privilege {
    User,
    Supervisor,
    Machine,
}

impl Privilege {
    pub fn bits(&self) -> u64 {
        match self {
            Privilege::Machine => 3,
            Privilege::Supervisor => 1,
            Privilege::User => 0,
        }
    }

    pub fn from_bits(bits: u64) -> Option<Privilege> {
        match bits {
            0 => Some(Privilege::User),
            1 => Some(Privilege::Supervisor),
            3 => Some(Privilege::Machine),
            _ => None,
        }
    }

    pub fn letter(&self) -> &'static [u8] {
        match self {
            Privilege::Machine => b"M",
            Privilege::Supervisor => b"S",
            Privilege::User => b"U",
        }
    }
}
