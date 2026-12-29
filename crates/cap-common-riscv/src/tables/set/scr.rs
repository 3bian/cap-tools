// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::super::name::Name;

#[derive(Clone, Copy)]
pub struct Scr {
    pub insn: Name,
    pub name: Name,
    pub number: u32,
}
