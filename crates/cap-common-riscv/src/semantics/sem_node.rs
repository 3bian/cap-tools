// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::MAX_ARGS;
use super::SemKeyword;
use super::SemOp;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SemNode {
    Int(u64),
    Bool(bool),
    Keyword(SemKeyword),
    Pc,
    Pcc,
    FixedReg(u8),
    Operand(u8),
    Local(u8),
    Let {
        slot: u8,
        value: u16,
        body: u16,
    },
    Seq {
        items: [u16; MAX_ARGS],
        count: u8,
    },
    When {
        cond: u16,
        body: u16,
    },
    Call {
        op: SemOp,
        args: [u16; MAX_ARGS],
        count: u8,
    },
}
