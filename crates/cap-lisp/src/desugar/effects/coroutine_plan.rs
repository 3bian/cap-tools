// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::field::Field;
use cap_common::window::arena::Arena;
use cap_common::window::arena::BytePool;

use super::CAPTURE_REC;
use super::SUSPEND_REC;

pub struct CoroutinePlan {
    pub kind: u8,
    pub(super) suspends: Option<Arena>,
    pub(super) captures: Option<Arena>,
    pub(super) pool: Option<BytePool>,
}

impl CoroutinePlan {
    pub fn add_live_local(&mut self, mode: u8, name: &[u8], ty_text: &[u8]) -> Option<u32> {
        let mut pool = self.pool?;
        let mut caps = self.captures?;
        let noff = pool.append(name)? as u32;
        let toff = pool.append(ty_text)? as u32;
        let mut rec = [0u8; CAPTURE_REC];
        rec[0] = mode;
        Field::put32(&mut rec, 4, noff);
        Field::put32(&mut rec, 8, name.len() as u32);
        Field::put32(&mut rec, 12, toff);
        Field::put32(&mut rec, 16, ty_text.len() as u32);
        let id = caps.push(&rec)? as u32;
        self.pool = Some(pool);
        self.captures = Some(caps);
        Some(id)
    }

    pub fn add_suspend(&mut self, node_id: u32, live_mask: u64) -> Option<u32> {
        let mut suspends = self.suspends?;
        let state_id = (suspends.length() as u32) + 1;
        let mut rec = [0u8; SUSPEND_REC];
        Field::put32(&mut rec, 0, state_id);
        Field::put32(&mut rec, 4, node_id);
        Field::put32(&mut rec, 8, live_mask as u32);
        Field::put32(&mut rec, 12, (live_mask >> 32) as u32);
        suspends.push(&rec)?;
        self.suspends = Some(suspends);
        Some(state_id)
    }

    pub fn done_state(&self) -> u32 {
        (self.suspend_count() as u32) + 1
    }

    pub fn finish(&mut self) {
        if let Some(mut a) = self.suspends {
            a.free();
            self.suspends = None;
        }
        if let Some(mut a) = self.captures {
            a.free();
            self.captures = None;
        }
        if let Some(mut p) = self.pool {
            p.free();
            self.pool = None;
        }
    }

    pub fn local_count(&self) -> usize {
        match self.captures {
            Some(a) => a.length(),
            None => 0,
        }
    }

    pub fn new(kind: u8) -> CoroutinePlan {
        CoroutinePlan {
            kind,
            suspends: Arena::new(SUSPEND_REC, 16),
            captures: Arena::new(CAPTURE_REC, 32),
            pool: BytePool::new(4096),
        }
    }

    pub fn suspend_count(&self) -> usize {
        match self.suspends {
            Some(a) => a.length(),
            None => 0,
        }
    }
}
