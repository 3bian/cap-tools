// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct Flat {
    pub count: usize,
    pub offset: [u64; 2],
    pub size: [u64; 2],
    pub float: [bool; 2],
    pub signed: [bool; 2],
    pub cap: [bool; 2],
}

impl Flat {
    pub(super) fn floats(&self) -> usize {
        let mut n = 0;
        let mut i = 0;
        while i < self.count {
            if self.float[i] {
                n += 1;
            }
            i += 1;
        }
        n
    }

    pub(super) fn new() -> Flat {
        Flat {
            count: 0,
            offset: [0; 2],
            size: [0; 2],
            float: [false; 2],
            signed: [false; 2],
            cap: [false; 2],
        }
    }
}
