// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::target::capabilities::{Checked, Format};
use cap_common::target::target::Target;

/// ELF header `e_flags` bit distinguishing ratified RVY 1.0 objects from
/// default RVY 0.9.10-draft objects (`RVTBL-004`, `LD-009`).
pub const EF_RISCV_RVY_V1_0: u32 = 0x0008_0000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RvyProfile {
    V0_9_10,
    V1_0,
}

impl RvyProfile {
    pub const DEFAULT: RvyProfile = RvyProfile::V0_9_10;

    pub fn tag(self) -> &'static [u8] {
        match self {
            RvyProfile::V0_9_10 => b"rvy-0.9.10",
            RvyProfile::V1_0 => b"rvy-1.0",
        }
    }

    pub fn parse(word: &[u8]) -> Option<RvyProfile> {
        match word {
            b"rvy-0.9.10" | b"0.9.10" | b":rvy-0.9.10" => Some(RvyProfile::V0_9_10),
            b"rvy-1.0" | b"1.0" | b":rvy-1.0" => Some(RvyProfile::V1_0),
            _ => None,
        }
    }

    pub fn elf_flag(self) -> u32 {
        match self {
            RvyProfile::V0_9_10 => 0,
            RvyProfile::V1_0 => EF_RISCV_RVY_V1_0,
        }
    }

    pub fn from_elf_flags(flags: u32) -> RvyProfile {
        if flags & EF_RISCV_RVY_V1_0 != 0 {
            RvyProfile::V1_0
        } else {
            RvyProfile::V0_9_10
        }
    }
}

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
