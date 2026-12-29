// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::expr::CmpOp;

use super::sym_cap::SymCap;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SymVal {
    Unknown,
    Expr(u16),
    Sext32(u16),
    StackPtr(i64),
    CalleeSaved(u8),
    BoolCmp(CmpOp, u16, u16),
    Cap(SymCap),
    PcVal(usize),
}
