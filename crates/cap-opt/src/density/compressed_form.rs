// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CompressedForm {
    pub op: &'static [u8],
    pub keep_count: usize,
    pub keep: [usize; 3],
    pub mem_sp_imm: bool,
    pub mem_reg_imm: bool,
}
