// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct UnsafeSpan {
    pub outer_start: usize,
    pub outer_end: usize,
    pub inner_start: usize,
    pub inner_end: usize,
    pub vc_count: usize,
    pub proved_count: usize,
}

impl UnsafeSpan {
    pub fn empty() -> UnsafeSpan {
        UnsafeSpan {
            outer_start: 0,
            outer_end: 0,
            inner_start: 0,
            inner_end: 0,
            vc_count: 0,
            proved_count: 0,
        }
    }
}
