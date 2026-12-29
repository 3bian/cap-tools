// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_kernel::expr::MAX_NAME;

use super::MAX_UNFOLD_PARAMS;

#[derive(Clone, Copy)]
pub struct UnfoldDef {
    pub name: [u8; MAX_NAME],
    pub name_len: usize,
    pub params: [[u8; MAX_NAME]; MAX_UNFOLD_PARAMS],
    pub param_lens: [usize; MAX_UNFOLD_PARAMS],
    pub param_count: usize,
    pub body_start: usize,
    pub body_end: usize,
    pub span_start: usize,
    pub span_end: usize,
    pub marked_unfold: bool,
}

impl UnfoldDef {
    pub fn empty() -> UnfoldDef {
        UnfoldDef {
            name: [0u8; MAX_NAME],
            name_len: 0,
            params: [[0u8; MAX_NAME]; MAX_UNFOLD_PARAMS],
            param_lens: [0usize; MAX_UNFOLD_PARAMS],
            param_count: 0,
            body_start: 0,
            body_end: 0,
            span_start: 0,
            span_end: 0,
            marked_unfold: false,
        }
    }

    pub fn name_slice(&self) -> &[u8] {
        &self.name[..self.name_len]
    }
}
