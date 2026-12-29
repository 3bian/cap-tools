// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::ReplayToken;
use super::Tape;
use super::VerdictKind;

#[derive(Clone, Copy)]
pub struct PropertyOutcome {
    pub verdict: VerdictKind,
    pub samples_run: u32,
    pub shrink_steps: u32,
    pub failing_tape: Tape,
    pub replay_token: ReplayToken,
}
