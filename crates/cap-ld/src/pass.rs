// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    Load,
    Place,
    Write,
}

impl Pass {
    pub fn name(self) -> &'static [u8] {
        match self {
            Pass::Load => b"load",
            Pass::Place => b"place",
            Pass::Write => b"write",
        }
    }
}
