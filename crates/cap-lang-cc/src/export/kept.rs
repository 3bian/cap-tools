// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_infer::text::Name;

#[derive(Clone, Copy)]
pub(super) struct Kept {
    pub(super) name: Name,
    pub(super) local: Name,
    pub(super) start: usize,
    pub(super) length: usize,
}

impl Kept {
    pub(super) fn new() -> Kept {
        Kept {
            name: Name::new(),
            local: Name::new(),
            start: 0,
            length: 0,
        }
    }
}
