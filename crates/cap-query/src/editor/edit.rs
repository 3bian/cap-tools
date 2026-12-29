// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct Edit {
    pub unit: u64,
    pub start: u64,
    pub end: u64,
    pub first: u64,
    pub count: u64,
    pub seq: u64,
}
