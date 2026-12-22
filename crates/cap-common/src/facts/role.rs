// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Contributing,
    Merged,
    Primary,
}

impl Role {
    pub fn name(self) -> &'static [u8] {
        match self {
            Role::Contributing => b"contributing",
            Role::Merged => b"merged",
            Role::Primary => b"primary",
        }
    }
}
