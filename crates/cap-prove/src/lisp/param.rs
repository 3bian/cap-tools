// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_kernel::expr::{MAX_NAME, NO_EXPR};

#[derive(Clone, Copy)]
pub struct Param {
    pub name: [u8; MAX_NAME],
    pub name_len: usize,
    pub var_expr: u16,
    pub bounds: Option<(i128, i128)>,
    pub array_len: Option<i128>,
}

impl Param {
    pub fn empty() -> Param {
        Param {
            name: [0u8; MAX_NAME],
            name_len: 0,
            var_expr: NO_EXPR,
            bounds: None,
            array_len: None,
        }
    }

    pub fn name_slice(&self) -> &[u8] {
        &self.name[..self.name_len]
    }
}
