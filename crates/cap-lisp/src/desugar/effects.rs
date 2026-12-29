// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod coroutine_plan;
pub mod unwind_table;

pub use crate::desugar::effects::coroutine_plan::CoroutinePlan;
pub use crate::desugar::effects::unwind_table::UnwindTable;

pub const CAP_BORROW: u8 = 2;
pub const CAP_BORROW_MUT: u8 = 3;
pub const CAP_COPY: u8 = 0;
pub const CAP_COPY_THIS: u8 = 5;
pub const CAP_INIT: u8 = 6;
pub const CAP_MOVE: u8 = 1;
pub const CAP_THIS: u8 = 4;
pub const KIND_FN: u8 = 0;
pub const KIND_FN_MUT: u8 = 1;
pub const KIND_FN_ONCE: u8 = 2;
pub const SM_CPP_CORO: u8 = 0;
pub const SM_RUST_ASYNC: u8 = 1;
pub const SM_RUST_GEN: u8 = 2;

const CAPTURE_REC: usize = 20;
const LANDING_REC: usize = 24;
const SUSPEND_REC: usize = 16;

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
