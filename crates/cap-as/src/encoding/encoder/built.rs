// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::encoding::order::SLOTS;
use super::pending::Pending;

#[derive(Clone, Copy)]
pub struct Built {
    pub row: usize,
    pub word: u32,
    pub values: [i64; SLOTS],
    pub reloc: Option<Pending>,
    pub label: bool,
    pub resolved: bool,
}
