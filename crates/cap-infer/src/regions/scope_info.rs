// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ScopeInfo {
    pub id: u32,
    pub parent: u32,
    pub node: u32,
    pub depth: u32,
    pub is_loop: bool,
    pub has_unwind: bool,
    pub is_explicit_region: bool,
}
