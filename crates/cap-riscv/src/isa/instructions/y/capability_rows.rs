// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::tables::set::Set;


#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CapabilityRows {
    pub yaddi: usize,
    pub ly: usize,
    pub sy: usize,
    pub ymv: usize,
}

impl CapabilityRows {
    pub const NONE: CapabilityRows = CapabilityRows {
        yaddi: 0,
        ly: 0,
        sy: 0,
        ymv: 0,
    };

    pub fn find(set: &Set) -> Option<CapabilityRows> {
        Some(CapabilityRows {
            yaddi: set.usable(b"yaddi")?,
            ly: set.usable(b"ly")?,
            sy: set.usable(b"sy")?,
            ymv: set.usable(b"ymv")?,
        })
    }
}
