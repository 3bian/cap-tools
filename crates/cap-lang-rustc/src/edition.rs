// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Edition {
    Rust2021,
    Rust2024,
}

impl Edition {
    pub fn parse(text: &[u8]) -> Option<Edition> {
        match text {
            b"2021" => Some(Edition::Rust2021),
            b"2024" => Some(Edition::Rust2024),
            _ => None,
        }
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            Edition::Rust2021 => b"2021",
            Edition::Rust2024 => b"2024",
        }
    }
}
