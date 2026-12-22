// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::place::Place;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    Delete(Place),
    Insert(Place, u32, u32),
    Replace(Place, u32, u32),
}
