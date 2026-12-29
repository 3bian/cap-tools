// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::length::NONE;
use crate::relations::Lin;

#[derive(Clone, Copy)]
pub struct Plan {
    pub dim: u8,
    pub how: u8,
    pub lin: Lin,
    pub divisor: i64,
}

impl Plan {
    pub(super) fn none() -> Plan {
        Plan {
            dim: NONE,
            how: 0,
            lin: Lin::constant(0),
            divisor: 1,
        }
    }
}
