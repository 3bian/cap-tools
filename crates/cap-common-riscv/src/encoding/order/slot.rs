// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::Role;

#[derive(Clone, Copy)]
pub struct Slot {
    pub operand: u16,
    pub role: Role,
    pub optional: bool,
    pub default: i64,
}
