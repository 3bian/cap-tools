// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_elf::relocation_type::RelocationType;

#[derive(Clone, Copy)]
pub struct Pending {
    pub kind: RelocationType,
    pub symbol: u32,
    pub addend: i64,
}
