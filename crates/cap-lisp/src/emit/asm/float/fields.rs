// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::Field;

#[derive(Clone, Copy)]
pub struct Fields {
    pub count: usize,
    pub field: [Field; 2],
}

impl Fields {
    pub fn add(&mut self, float: bool, offset: u64, size: u64) -> bool {
        if self.count == 2 {
            return false;
        }
        self.field[self.count] = Field {
            offset,
            size,
            float,
            cap: false,
        };
        self.count += 1;
        true
    }

    pub fn new() -> Fields {
        let f = Field {
            offset: 0,
            size: 0,
            float: false,
            cap: false,
        };
        Fields {
            count: 0,
            field: [f; 2],
        }
    }
}
