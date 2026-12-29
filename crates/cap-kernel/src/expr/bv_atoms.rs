// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::exprs::Exprs;
use super::{MAX_BV_ATOMS, MAX_VARS, NO_EXPR};

#[derive(Clone, Copy)]
pub struct BvAtoms {
    pub nodes: [u16; MAX_BV_ATOMS],
    pub count: usize,
}

impl BvAtoms {
    pub fn col_count(&self, var_count: usize) -> usize {
        if self.count == 0 {
            var_count
        } else {
            MAX_VARS + self.count
        }
    }

    pub fn intern(&mut self, exprs: &Exprs, id: u16) -> Option<usize> {
        let mut i = 0;
        while i < self.count {
            if exprs.same(self.nodes[i], id) {
                return Some(MAX_VARS + i);
            }
            i += 1;
        }
        if self.count >= MAX_BV_ATOMS {
            return None;
        }
        let col = MAX_VARS + self.count;
        self.nodes[self.count] = id;
        self.count += 1;
        Some(col)
    }

    pub fn new() -> BvAtoms {
        BvAtoms {
            nodes: [NO_EXPR; MAX_BV_ATOMS],
            count: 0,
        }
    }
}
