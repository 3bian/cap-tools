// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// Cross-TU spatial pointer classification lattice: `Unchecked < Single < Buffer`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SpatialClass {
    Unchecked = 0,
    Single = 1,
    Buffer = 2,
}

impl SpatialClass {
    pub fn join(self, other: SpatialClass) -> SpatialClass {
        if (self as u8) >= (other as u8) {
            self
        } else {
            other
        }
    }
}
