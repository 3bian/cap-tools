// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::word::Word;

#[derive(Clone, Copy)]
pub struct Delete {
    pub relation: Word,
    pub condition: u32,
    pub at: u32,
}
