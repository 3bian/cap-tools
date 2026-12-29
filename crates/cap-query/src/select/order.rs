// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::word::Word;

#[derive(Clone, Copy)]
pub struct Order {
    pub name: Word,
    pub descending: bool,
    pub at: u32,
}
