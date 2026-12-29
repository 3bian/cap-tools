// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::VerdictKind;

#[derive(Clone, Copy)]
pub struct ModelOutcome {
    pub verdict: VerdictKind,
    pub states_explored: usize,
    pub max_depth_reached: usize,
    pub violating_state: u32,
}
