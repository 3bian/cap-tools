// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrapOp {
    Add,
    Sub,
    Mul,
}

impl TrapOp {
    pub fn wrap_name(self) -> &'static [u8] {
        match self {
            TrapOp::Add => b"add.wrap",
            TrapOp::Sub => b"sub.wrap",
            TrapOp::Mul => b"mul.wrap",
        }
    }
}
