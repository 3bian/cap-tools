// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct HdrEntry {
    pub initial_loc: u64,
    pub fde_address: u64,
}
