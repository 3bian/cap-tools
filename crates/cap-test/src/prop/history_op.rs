// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct HistoryOp {
    pub op_id: u8,
    pub arg: i32,
    pub ret: i32,
    pub invoke_t: u32,
    pub return_t: u32,
}
