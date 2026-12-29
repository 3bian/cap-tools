// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::DIMS;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub a: [i8; DIMS],
    pub c: i32,
}
