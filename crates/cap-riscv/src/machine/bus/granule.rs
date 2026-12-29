// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Granule {
    pub address: u64,
    pub metadata: u64,
    pub tag: bool,
}
