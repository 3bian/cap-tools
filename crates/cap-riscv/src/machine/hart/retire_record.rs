// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::CsrWrites;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct RetireRecord {
    pub csr_writes: CsrWrites,
    pub float_register_write: Option<(u32, u64)>,
    pub register_capability: Option<(u64, bool)>,
    pub register_write: Option<(u32, u64)>,
}

impl RetireRecord {
    pub const BLANK: RetireRecord = RetireRecord {
        csr_writes: CsrWrites::EMPTY,
        float_register_write: None,
        register_capability: None,
        register_write: None,
    };

    pub fn reset(&mut self) {
        self.csr_writes.clear();
        self.float_register_write = None;
        self.register_capability = None;
        self.register_write = None;
    }
}
