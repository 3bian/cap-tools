// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::StepMode;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct SourceStep {
    pub function: Option<(u64, u64)>,
    pub mode: StepMode,
    pub origin: Option<(u32, u64)>,
    pub previous_pc: u64,
    pub return_to: Option<u64>,
    pub stack: Option<u64>,
    pub steps: u64,
}
