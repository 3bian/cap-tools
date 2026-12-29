// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct Layout {
    pub ra: u64,
    pub s0: u64,
    pub save_ra: bool,
    pub callee: u64,
    pub float_callee: u64,
    pub named: u64,
    pub integers: u64,
    pub capabilities: u64,
    pub transfer: u64,
    pub size: u64,
    pub realigned: bool,
    pub dynamic_sp: bool,
    pub align: u64,
    pub millicode_id: u8,
    pub millicode_bytes: u64,
    pub extra_frame: u64,
}
