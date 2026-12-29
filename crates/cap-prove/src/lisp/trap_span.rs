// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::TrapOp;

#[derive(Clone, Copy)]
pub struct TrapSpan {
    pub head_start: usize,
    pub head_end: usize,
    pub op: TrapOp,
    pub vc_count: usize,
    pub proved_count: usize,
}

impl TrapSpan {
    pub fn empty() -> TrapSpan {
        TrapSpan {
            head_start: 0,
            head_end: 0,
            op: TrapOp::Add,
            vc_count: 0,
            proved_count: 0,
        }
    }
}
