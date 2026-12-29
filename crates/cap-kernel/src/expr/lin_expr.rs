// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::MAX_LIN_COLS;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LinExpr {
    pub coeffs: [i128; MAX_LIN_COLS],
    pub constant: i128,
}

impl LinExpr {
    pub fn add(&self, other: &LinExpr, var_count: usize) -> Option<LinExpr> {
        let mut out = LinExpr::zero();
        out.constant = self.constant.checked_add(other.constant)?;
        let mut i = 0;
        while i < var_count {
            out.coeffs[i] = self.coeffs[i].checked_add(other.coeffs[i])?;
            i += 1;
        }
        Some(out)
    }

    pub fn scale(&self, factor: i128, var_count: usize) -> Option<LinExpr> {
        let mut out = LinExpr::zero();
        out.constant = self.constant.checked_mul(factor)?;
        let mut i = 0;
        while i < var_count {
            out.coeffs[i] = self.coeffs[i].checked_mul(factor)?;
            i += 1;
        }
        Some(out)
    }

    pub fn sub(&self, other: &LinExpr, var_count: usize) -> Option<LinExpr> {
        let mut out = LinExpr::zero();
        out.constant = self.constant.checked_sub(other.constant)?;
        let mut i = 0;
        while i < var_count {
            out.coeffs[i] = self.coeffs[i].checked_sub(other.coeffs[i])?;
            i += 1;
        }
        Some(out)
    }

    pub fn zero() -> LinExpr {
        LinExpr {
            coeffs: [0i128; MAX_LIN_COLS],
            constant: 0,
        }
    }
}
