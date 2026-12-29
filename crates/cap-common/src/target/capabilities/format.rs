// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Cheriot,
    None,
    Y,
}

impl Format {
    pub fn name(self) -> &'static [u8] {
        match self {
            Format::Cheriot => b"cheriot",
            Format::None => b"none",
            Format::Y => b"y",
        }
    }
}
