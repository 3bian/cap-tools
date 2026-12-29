// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct SpiSettings {
    pub mode: u64,
    pub least_significant_first: bool,
    pub speed: u64,
}
