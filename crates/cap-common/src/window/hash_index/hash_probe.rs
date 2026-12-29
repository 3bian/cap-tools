// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct HashProbe {
    pub(super) slot: u64,
    pub(super) remaining: u64,
}
