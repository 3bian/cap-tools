// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct Region {
    pub origin: u64,
    pub size: u64,
    pub given: bool,
}
