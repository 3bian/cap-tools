// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT


#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Pushed {
    pub payload: usize,
    pub replies: usize,
    pub failed: bool,
}
