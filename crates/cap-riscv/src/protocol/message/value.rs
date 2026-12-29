// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Value {
    Boolean(bool),
    Integer(u64),
    Text { start: u32, length: u32 },
    Bytes { start: u32, length: u32 },
}
