// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::facts::{Table, WIDTH};
use crate::select::JOINS;

#[derive(Clone, Copy)]
pub struct Plan {
    pub tables: [usize; JOINS + 1],
    pub count: usize,
    pub maps: [[u8; WIDTH]; JOINS + 1],
    pub keys: [[bool; WIDTH]; JOINS + 1],
    pub schema: Table,
}
