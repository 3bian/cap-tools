// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod checks;
pub mod enforced_by;
pub mod enforcement;
pub mod kind_check;

pub use crate::safety::checks::Checks;
pub use crate::safety::enforced_by::EnforcedBy;
pub use crate::safety::enforcement::Enforcement;
pub use crate::safety::kind_check::KindCheck;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Safety {
    Spatial,
    Temporal,
    Raii,
}

impl Safety {
    pub fn name(self) -> &'static [u8] {
        match self {
            Safety::Spatial => b"spatial",
            Safety::Temporal => b"temporal",
            Safety::Raii => b"raii",
        }
    }
}
