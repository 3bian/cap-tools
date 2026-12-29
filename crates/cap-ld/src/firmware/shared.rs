// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::label::Label;

#[derive(Clone, Copy)]
pub struct Shared {
    pub name: Label,
    pub size: u64,
    pub section: u32,
}
