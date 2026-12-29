// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct FetchWindow {
    pub base: u64,
    pub metadata: u64,
    pub top: u128,
}
