// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct CsrWrites {
    pub(super) count: usize,
    pub(super) entries: [(u16, u64); 6],
}

impl CsrWrites {
    pub const EMPTY: CsrWrites = CsrWrites {
        count: 0,
        entries: [(0, 0); 6],
    };

    pub fn clear(&mut self) {
        self.count = 0;
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn entry(&self, index: usize) -> (u16, u64) {
        self.entries[index]
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn push(&mut self, write: (u16, u64)) {
        if self.count < 6 {
            self.entries[self.count] = write;
            self.count += 1;
        }
    }
}
