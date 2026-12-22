// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Name {
    pub index: u32,
}

impl Name {
    pub fn index(self) -> u32 {
        self.index
    }
}
