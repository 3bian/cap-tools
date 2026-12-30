// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::length::NONE;
use crate::text::Name;

use super::KEY;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Dim {
    pub kind: u8,
    pub key: u8,
    pub text: Name,
    pub vars: u128,
    pub var: u8,
    pub param: u8,
}

impl Dim {
    pub fn empty() -> Dim {
        Dim {
            kind: KEY,
            key: NONE,
            text: Name::new(),
            vars: 0,
            var: NONE,
            param: NONE,
        }
    }
}
