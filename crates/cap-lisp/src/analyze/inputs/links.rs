// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::LINKS;

#[derive(Clone, Copy)]
pub struct Links {
    pub(super) names: [(u32, u32); LINKS],
    pub(super) count: usize,
}

impl Links {
    pub(crate) fn new() -> Links {
        Links {
            names: [(0, 0); LINKS],
            count: 0,
        }
    }
}
