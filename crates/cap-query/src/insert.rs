// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::place::Place;
use crate::word::Word;

pub const DATA: usize = 16;

#[derive(Clone, Copy)]
pub struct Insert {
    pub relation: Word,
    pub place: Place,
    pub target: u64,
    pub target_at: u32,
    pub data: [u32; DATA],
    pub count: usize,
    pub at: u32,
}
