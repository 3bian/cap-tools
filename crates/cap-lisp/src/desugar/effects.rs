// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::field::Field;
use cap_common::window::arena::{Arena, BytePool};

pub const CAP_COPY: u8 = 0;
pub const CAP_MOVE: u8 = 1;
pub const CAP_BORROW: u8 = 2;
pub const CAP_BORROW_MUT: u8 = 3;
pub const CAP_THIS: u8 = 4;
pub const CAP_COPY_THIS: u8 = 5;
pub const CAP_INIT: u8 = 6;

pub const KIND_FN: u8 = 0;
pub const KIND_FN_MUT: u8 = 1;
pub const KIND_FN_ONCE: u8 = 2;

pub const SM_CPP_CORO: u8 = 0;
pub const SM_RUST_ASYNC: u8 = 1;
pub const SM_RUST_GEN: u8 = 2;

const CAPTURE_REC: usize = 20;

const SUSPEND_REC: usize = 16;

const LANDING_REC: usize = 24;

pub fn infer_closure_kind(modes: &[u8]) -> u8 {
    let mut kind = KIND_FN;
    let mut i = 0usize;
    while i < modes.len() {
        if modes[i] == CAP_MOVE {
            return KIND_FN_ONCE;
        }
        if modes[i] == CAP_BORROW_MUT {
            kind = KIND_FN_MUT;
        }
        i += 1;
    }
    kind
}

pub fn parse_capture_mode(kw: &[u8]) -> Option<u8> {
    match kw {
        b":copy" => Some(CAP_COPY),
        b":move" => Some(CAP_MOVE),
        b":borrow" => Some(CAP_BORROW),
        b":borrow-mut" => Some(CAP_BORROW_MUT),
        b":this" => Some(CAP_THIS),
        b":copy-this" => Some(CAP_COPY_THIS),
        b":init" => Some(CAP_INIT),
        _ => None,
    }
}

pub struct CoroutinePlan {
    pub kind: u8,
    suspends: Option<Arena>,
    captures: Option<Arena>,
    pool: Option<BytePool>,
}

impl CoroutinePlan {
    pub fn new(kind: u8) -> CoroutinePlan {
        CoroutinePlan {
            kind,
            suspends: Arena::new(SUSPEND_REC, 16),
            captures: Arena::new(CAPTURE_REC, 32),
            pool: BytePool::new(4096),
        }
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

    pub fn suspend_count(&self) -> usize {
        match self.suspends {
            Some(a) => a.length(),
            None => 0,
        }
    }

    pub fn local_count(&self) -> usize {
        match self.captures {
            Some(a) => a.length(),
            None => 0,
        }
    }

    pub fn done_state(&self) -> u32 {
        (self.suspend_count() as u32) + 1
    }
}

pub struct UnwindTable {
    pads: Option<Arena>,
    pool: Option<BytePool>,
}

impl UnwindTable {
    pub fn new() -> UnwindTable {
        UnwindTable {
            pads: Arena::new(LANDING_REC, 16),
            pool: BytePool::new(4096),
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
}
