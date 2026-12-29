// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_elf::relocation_type::RelocationType;

#[derive(Clone, Copy)]
pub struct Recorded {
    pub offset: u64,
    pub target: u32,
    pub section: bool,
    pub kind: RelocationType,
    pub addend: i64,
}
