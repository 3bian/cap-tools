// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::field::Field;
use cap_common::window::arena::Arena;
use cap_common::window::arena::BytePool;

use super::LANDING_REC;

pub struct UnwindTable {
    pub(super) pads: Option<Arena>,
    pub(super) pool: Option<BytePool>,
}

impl UnwindTable {
    pub fn add_region(
        &mut self,
        start_lbl: u32,
        end_lbl: u32,
        pad_lbl: u32,
        action: u32,
        rtti_sym: &[u8],
    ) -> Option<u32> {
        let mut pool = self.pool?;
        let mut pads = self.pads?;
        let roff = pool.append(rtti_sym)? as u32;
        let mut rec = [0u8; LANDING_REC];
        Field::put32(&mut rec, 0, start_lbl);
        Field::put32(&mut rec, 4, end_lbl);
        Field::put32(&mut rec, 8, pad_lbl);
        Field::put32(&mut rec, 12, action);
        Field::put32(&mut rec, 16, roff);
        Field::put32(&mut rec, 20, rtti_sym.len() as u32);
        let id = pads.push(&rec)? as u32;
        self.pool = Some(pool);
        self.pads = Some(pads);
        Some(id)
    }

    pub fn count(&self) -> usize {
        match self.pads {
            Some(a) => a.length(),
            None => 0,
        }
    }

    pub fn finish(&mut self) {
        if let Some(mut a) = self.pads {
            a.free();
            self.pads = None;
        }
        if let Some(mut p) = self.pool {
            p.free();
            self.pool = None;
        }
    }

    pub fn new() -> UnwindTable {
        UnwindTable {
            pads: Arena::new(LANDING_REC, 16),
            pool: BytePool::new(4096),
        }
    }
}
