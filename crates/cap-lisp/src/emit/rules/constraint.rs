// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::shape::word::Word;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Constraint {
    pub variable: Word,
    pub kind: u8,
    pub bits: u32,
}
