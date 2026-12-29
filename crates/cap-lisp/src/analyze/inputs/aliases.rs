// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::ALIASES;

#[derive(Clone, Copy)]
pub struct Aliases {
    pub(super) names: [(u32, u32, u32); ALIASES],
    pub(super) count: usize,
}

impl Aliases {
    pub(crate) fn new() -> Aliases {
        Aliases {
            names: [(0, 0, 0); ALIASES],
            count: 0,
        }
    }
}
