// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod rvy_profile;

use cap_common::target::capabilities::{Checked, Format};
use cap_common::target::target::Target;

pub use crate::flavour::rvy_profile::RvyProfile;

/// ELF header `e_flags` bit distinguishing ratified RVY 1.0 objects from
/// default RVY 0.9.10-draft objects (`RVTBL-004`, `LD-009`).
pub const EF_RISCV_RVY_V1_0: u32 = 0x0008_0000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Flavour {
    Cheriot,
    Plain,
    Y,
}

impl Flavour {
    pub fn from_name(path: &[u8]) -> Option<Flavour> {
        let mut start = path.len();
        while start > 0 && path[start - 1] != b'/' {
            start -= 1;
        }
        match &path[start..] {
            b"cap-as-riscv" => Some(Flavour::Plain),
            b"cap-as-riscv-y" => Some(Flavour::Y),
            b"cap-as-riscv-cheriot" => Some(Flavour::Cheriot),
            _ => None,
        }
    }

    pub fn from_target(target: &Target) -> Flavour {
        if target.capabilities.checked != Checked::Hardware {
            return Flavour::Plain;
        }
        match target.capabilities.format {
            Format::Cheriot => Flavour::Cheriot,
            Format::Y => Flavour::Y,
            Format::None => Flavour::Plain,
        }
    }
}
