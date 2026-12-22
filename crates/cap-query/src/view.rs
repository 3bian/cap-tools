// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::facts::WIDTH;
use crate::word::Word;

pub const SELECTS: usize = 16;

#[derive(Clone, Copy)]
pub struct View {
    pub name: Word,
    pub columns: [Word; WIDTH],
    pub count: usize,
    pub selects: [u32; SELECTS],
    pub select_count: usize,
    pub at: u32,
}
