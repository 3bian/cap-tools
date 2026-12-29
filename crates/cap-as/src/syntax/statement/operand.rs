// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::NO_SYMBOL;
use super::expr::Expr;
use super::kind::Kind;

#[derive(Clone, Copy)]
pub struct Operand {
    pub kind: Kind,
    pub key: u32,
    pub base: u32,
    pub expr: Expr,
    pub start: usize,
    pub length: usize,
}

impl Operand {
    pub const fn empty() -> Operand {
        Operand {
            kind: Kind::Expr,
            key: NO_SYMBOL,
            base: NO_SYMBOL,
            expr: Expr::number(0),
            start: 0,
            length: 0,
        }
    }

    pub const fn expr(expr: Expr) -> Operand {
        Operand {
            kind: Kind::Expr,
            key: NO_SYMBOL,
            base: NO_SYMBOL,
            expr,
            start: 0,
            length: 0,
        }
    }
}
