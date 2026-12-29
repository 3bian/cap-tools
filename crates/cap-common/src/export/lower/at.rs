// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct At {
    pub node: Option<u64>,
    pub file: u64,
    pub start: u64,
    pub end: u64,
}
