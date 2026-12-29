// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT


use super::MAX_CUT_REGS;

#[derive(Clone, Copy)]
pub struct CutPoint {
    pub pc: usize,
    pub regs: [(u8, u16); MAX_CUT_REGS],
    pub reg_count: usize,
    pub inv: u16,
}

impl CutPoint {
    pub fn empty() -> CutPoint {
        CutPoint {
            pc: 0,
            regs: [(0, 0); MAX_CUT_REGS],
            reg_count: 0,
            inv: crate::expr::NO_EXPR,
        }
    }
}
