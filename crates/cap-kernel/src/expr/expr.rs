// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::cmp_op::CmpOp;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Expr {
    Int(i128),
    Bool(bool),
    Var(u16),
    Neg(u16),
    Add(u16, u16),
    Sub(u16, u16),
    Mul(u16, u16),
    BitAnd(u16, u16),
    BitOr(u16, u16),
    BitXor(u16, u16),
    Shl(u16, u16),
    Shr(u16, u16),
    Ite(u16, u16, u16),
    Cmp(CmpOp, u16, u16),
    Not(u16),
    And(u16, u16),
    Or(u16, u16),
    Implies(u16, u16),
}
