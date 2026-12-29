// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_elf::symbol::Symbol;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub global: u32,
    pub local: u32,
    pub symbol: Symbol,
}
