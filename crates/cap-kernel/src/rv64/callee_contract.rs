// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT


use super::MAX_CALLEE_CLAUSES;

#[derive(Clone, Copy)]
pub struct CalleeContract {
    pub call_pc: usize,
    pub is_tail: bool,
    pub pre: [u16; MAX_CALLEE_CLAUSES],
    pub pre_count: usize,
    pub post: [u16; MAX_CALLEE_CLAUSES],
    pub post_count: usize,
    pub ret_var: u16,
}

impl CalleeContract {
    pub fn empty() -> CalleeContract {
        CalleeContract {
            call_pc: 0,
            is_tail: false,
            pre: [0; MAX_CALLEE_CLAUSES],
            pre_count: 0,
            post: [0; MAX_CALLEE_CLAUSES],
            post_count: 0,
            ret_var: crate::expr::NO_EXPR,
        }
    }
}
