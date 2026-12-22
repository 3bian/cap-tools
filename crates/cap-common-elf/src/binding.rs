// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Binding {
    Global,
    Local,
    Other(u8),
    Weak,
}

impl Binding {
    pub fn from_number(number: u8) -> Binding {
        match number {
            0 => Binding::Local,
            1 => Binding::Global,
            2 => Binding::Weak,
            n => Binding::Other(n),
        }
    }

    pub fn number(self) -> u8 {
        match self {
            Binding::Global => 1,
            Binding::Local => 0,
            Binding::Other(n) => n,
            Binding::Weak => 2,
        }
    }
}
