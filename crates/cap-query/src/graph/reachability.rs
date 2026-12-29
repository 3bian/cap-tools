// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::MAX_NODES;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Reachability {
    pub reached: [bool; MAX_NODES],
    pub count: usize,
    pub steps_used: u32,
    pub cycle_detected: bool,
    pub fuel_exhausted: bool,
    pub flag_reached: bool,
    pub indirect_call_reached: bool,
}
