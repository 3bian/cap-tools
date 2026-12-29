// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::flag::Flag;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Found {
    pub flag: Flag,
    pub at: usize,
    pub next: bool,
}
