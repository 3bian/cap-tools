// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::Flat;

#[derive(Clone, Copy)]
pub enum Choice {
    Normal,
    Float,
    Flat(Flat),
}
