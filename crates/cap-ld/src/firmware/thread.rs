// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::label::Label;

#[derive(Clone, Copy)]
pub struct Thread {
    pub name: Label,
    pub compartment: Label,
    pub entry: Label,
    pub priority: u64,
    pub stack_size: u64,
    pub frames: u64,
    pub guard_page: bool,
    pub guard: u32,
    pub guard_label: Label,
    pub stack: u32,
    pub trusted: u32,
    pub entry_symbol: u32,
}
