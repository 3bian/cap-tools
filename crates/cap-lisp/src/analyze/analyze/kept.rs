// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub struct Kept {
    pub list: [u32; 256],
    pub count: usize,
    pub(super) full: bool,
}

impl Kept {
    pub(super) fn add(&mut self, index: u32) -> bool {
        if self.count < 256 {
            self.list[self.count] = index;
            self.count += 1;
            return true;
        }
        false
    }

    pub(crate) fn new() -> Kept {
        Kept {
            list: [0; 256],
            count: 0,
            full: false,
        }
    }
}
