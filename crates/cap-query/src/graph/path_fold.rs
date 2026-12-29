// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PathFold {
    pub max_weight: u64,
    pub max_secondary: u64,
    pub steps_used: u32,
    pub cycle_detected: bool,
    pub fuel_exhausted: bool,
    pub flag_on_path: bool,
}
