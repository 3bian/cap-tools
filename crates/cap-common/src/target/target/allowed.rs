// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Allowed {
    pub module: [u8; 32],
    pub module_length: usize,
    pub version: [u8; 64],
    pub version_length: usize,
}
