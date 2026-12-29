// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    pub status: i32,
    pub counts: crate::gate::Counts,
    pub signatures: u64,
}
