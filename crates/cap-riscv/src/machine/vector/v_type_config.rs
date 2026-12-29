// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct VTypeConfig {
    pub sew_bytes: usize,
    pub sew_bits: u32,
    pub vlmax: u64,
    pub tail_agnostic: bool,
    pub mask_agnostic: bool,
    pub emul_regs: usize,
}
