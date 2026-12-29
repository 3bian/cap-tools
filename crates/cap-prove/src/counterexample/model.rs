// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_kernel::expr::MAX_VARS;

#[derive(Clone, Copy)]
pub struct Model {
    pub vals: [i128; MAX_VARS],
    pub count: usize,
}

impl Model {
    pub fn empty(count: usize) -> Model {
        Model {
            vals: [0i128; MAX_VARS],
            count,
        }
    }
}
