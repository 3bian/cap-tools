// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_kernel::expr::MAX_NAME;

#[derive(Clone, Copy)]
pub struct DefnSpan {
    pub start: usize,
    pub end: usize,
    pub name: [u8; MAX_NAME],
    pub name_len: usize,
    pub has_contracts: bool,
    pub has_unproven_verdict: bool,
    pub verdict_start: usize,
    pub verdict_end: usize,
}

impl DefnSpan {
    pub fn empty() -> DefnSpan {
        DefnSpan {
            start: 0,
            end: 0,
            name: [0u8; MAX_NAME],
            name_len: 0,
            has_contracts: false,
            has_unproven_verdict: false,
            verdict_start: 0,
            verdict_end: 0,
        }
    }

    pub fn name_slice(&self) -> &[u8] {
        &self.name[..self.name_len]
    }
}
