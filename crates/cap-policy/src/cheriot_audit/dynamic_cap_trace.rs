// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct DynamicCapTrace {
    pub otype: u32,
    pub expected_otype: u32,
    pub sealed: bool,
    pub perms: u32,
    pub forbidden_perms: u32,
    pub delegated_reg_mask: u32,
    pub allowed_reg_mask: u32,
}
