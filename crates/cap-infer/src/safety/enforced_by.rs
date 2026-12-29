// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EnforcedBy {
    None,
    HardwareY,
    HardwareCheriot,
    SoftY,
    SoftCheriot,
}

impl EnforcedBy {
    pub fn name(self) -> &'static [u8] {
        match self {
            EnforcedBy::None => b"none",
            EnforcedBy::HardwareY => b"hardware-y",
            EnforcedBy::HardwareCheriot => b"hardware-cheriot",
            EnforcedBy::SoftY => b"soft-y",
            EnforcedBy::SoftCheriot => b"soft-cheriot",
        }
    }
}
