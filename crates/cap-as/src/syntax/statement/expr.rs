// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::operator::Operator;
use super::{HERE, NO_SYMBOL};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Expr {
    pub operator: Operator,
    pub plus: u32,
    pub minus: u32,
    pub addend: i64,
}

impl Expr {
    pub fn combine(self, other: Expr, negate: bool) -> Option<Expr> {
        let (p, m) = if negate {
            (other.minus, other.plus)
        } else {
            (other.plus, other.minus)
        };
        if (p != NO_SYMBOL && self.plus != NO_SYMBOL)
            || (m != NO_SYMBOL && self.minus != NO_SYMBOL)
            || (self.operator != Operator::None && other.operator != Operator::None)
        {
            return None;
        }
        let operator = if self.operator != Operator::None {
            self.operator
        } else {
            other.operator
        };
        let addend = if negate {
            self.addend.wrapping_sub(other.addend)
        } else {
            self.addend.wrapping_add(other.addend)
        };
        Some(Expr {
            operator,
            plus: if p != NO_SYMBOL { p } else { self.plus },
            minus: if m != NO_SYMBOL { m } else { self.minus },
            addend,
        })
    }

    pub fn is_name(&self) -> bool {
        self.operator == Operator::None
            && self.plus != NO_SYMBOL
            && self.plus != HERE
            && self.minus == NO_SYMBOL
            && self.addend == 0
    }

    pub fn is_number(&self) -> bool {
        self.operator == Operator::None && self.plus == NO_SYMBOL && self.minus == NO_SYMBOL
    }

    pub const fn number(value: i64) -> Expr {
        Expr {
            operator: Operator::None,
            plus: NO_SYMBOL,
            minus: NO_SYMBOL,
            addend: value,
        }
    }

    pub const fn symbol(name: u32) -> Expr {
        Expr {
            operator: Operator::None,
            plus: name,
            minus: NO_SYMBOL,
            addend: 0,
        }
    }
}
