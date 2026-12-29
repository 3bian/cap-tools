// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::MAX_LIN_COLS;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LinIneq {
    pub coeffs: [i128; MAX_LIN_COLS],
    pub rhs: i128,
}

impl LinIneq {
    pub fn add_scaled(&mut self, other: &LinIneq, weight: i128, var_count: usize) -> bool {
        if weight < 0 {
            return false;
        }
        if weight == 0 {
            return true;
        }
        let dr = match other.rhs.checked_mul(weight) {
            Some(v) => v,
            None => return false,
        };
        self.rhs = match self.rhs.checked_add(dr) {
            Some(v) => v,
            None => return false,
        };
        let mut i = 0;
        while i < var_count {
            let dc = match other.coeffs[i].checked_mul(weight) {
                Some(v) => v,
                None => return false,
            };
            self.coeffs[i] = match self.coeffs[i].checked_add(dc) {
                Some(v) => v,
                None => return false,
            };
            i += 1;
        }
        true
    }

    pub fn is_contradiction(&self, var_count: usize) -> bool {
        if self.rhs >= 0 {
            return false;
        }
        let mut i = 0;
        while i < var_count {
            if self.coeffs[i] != 0 {
                return false;
            }
            i += 1;
        }
        true
    }

    pub fn zero() -> LinIneq {
        LinIneq {
            coeffs: [0i128; MAX_LIN_COLS],
            rhs: 0,
        }
    }
}
