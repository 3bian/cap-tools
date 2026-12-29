// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Value {
    Reg(u32),
    Pair(u32, u32),
    Addr(u32),
    Unit,
    Never,
}
