// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_kernel::check::MAX_HYPS;
use cap_kernel::expr::NO_EXPR;

use super::MAX_LOOP_VARS;

#[derive(Clone, Copy)]
pub struct LoopInfo {
    pub active: bool,
    pub vars: [u16; MAX_LOOP_VARS],
    pub inits: [u16; MAX_LOOP_VARS],
    pub nexts: [u16; MAX_LOOP_VARS],
    pub var_count: usize,
    pub cond: u16,
    pub inv: u16,
    pub pre_hyps: [u16; MAX_HYPS],
    pub pre_hyp_count: usize,
}

impl LoopInfo {
    pub fn empty() -> LoopInfo {
        LoopInfo {
            active: false,
            vars: [0u16; MAX_LOOP_VARS],
            inits: [0u16; MAX_LOOP_VARS],
            nexts: [0u16; MAX_LOOP_VARS],
            var_count: 0,
            cond: NO_EXPR,
            inv: NO_EXPR,
            pre_hyps: [0u16; MAX_HYPS],
            pre_hyp_count: 0,
        }
    }
}
