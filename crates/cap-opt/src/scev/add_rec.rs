// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::tree::Short;

use super::overflow_mode::OverflowMode;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct AddRec {
    pub var: Short,
    pub start: i64,
    pub step: i64,
    pub overflow: OverflowMode,
    pub limit_var: Short,
    pub limit_const: Option<i64>,
    pub strict_lt: bool,
}
