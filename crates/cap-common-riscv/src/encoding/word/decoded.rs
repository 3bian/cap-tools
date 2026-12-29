// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::super::order::{Order, SLOTS};

#[derive(Clone, Copy)]
pub struct Decoded {
    pub row: usize,
    pub order: Order,
    pub values: [i64; SLOTS],
}
