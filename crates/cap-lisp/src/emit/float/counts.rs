// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct Counts {
    pub ints: usize,
    pub floats: usize,
}

impl Counts {
    pub fn new() -> Counts {
        Counts { ints: 0, floats: 0 }
    }
}
