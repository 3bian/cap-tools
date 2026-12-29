// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::safety::EnforcedBy;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TemporalFallback {
    SharedOrClone,
    HardwareCheriot,
}

impl TemporalFallback {
    pub fn enforced_by(self) -> EnforcedBy {
        match self {
            TemporalFallback::HardwareCheriot => EnforcedBy::HardwareCheriot,
            TemporalFallback::SharedOrClone => EnforcedBy::None,
        }
    }

    pub fn recommendation(self) -> &'static [u8] {
        match self {
            TemporalFallback::HardwareCheriot => {
                b"hardware CHERIoT revocation (:enforced-by :hardware-cheriot)"
            }
            TemporalFallback::SharedOrClone => {
                b"use shared ownership (Rc/Arc), explicit clone, or restructure lifetime"
            }
        }
    }
}
