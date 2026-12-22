// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::word::Word;

pub const SETS: usize = 4;

#[derive(Clone, Copy)]
pub struct Update {
    pub relation: Word,
    pub columns: [Word; SETS],
    pub column_ats: [u32; SETS],
    pub values: [u32; SETS],
    pub count: usize,
    pub condition: u32,
    pub at: u32,
}
