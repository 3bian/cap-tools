// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::target::capabilities::Format as TargetFormat;
use cap_common::target::target::Target;

use super::cheriot;
use super::y;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Format {
    Cheriot,
    Y,
}

impl Format {
    pub fn from_target(target: &Target) -> Option<Format> {
        match target.capabilities.format {
            TargetFormat::Cheriot => Some(Format::Cheriot),
            TargetFormat::Y => Some(Format::Y),
            TargetFormat::None => None,
        }
    }

    pub fn granule_bytes(self) -> u64 {
        match self {
            Format::Cheriot => cheriot::GRANULE_BYTES,
            Format::Y => y::GRANULE_BYTES,
        }
    }

    pub fn representable_length(self, length: u64) -> u64 {
        match self {
            Format::Cheriot => u64::from(cheriot::Capability::representable_length(length as u32)),
            Format::Y => y::Capability::representable_length(length),
        }
    }

    pub fn representable_mask(self, length: u64) -> u64 {
        match self {
            Format::Cheriot => u64::from(cheriot::Capability::representable_mask(length as u32)),
            Format::Y => y::Capability::representable_mask(length),
        }
    }
}
