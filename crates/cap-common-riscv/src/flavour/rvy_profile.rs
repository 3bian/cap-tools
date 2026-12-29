// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::EF_RISCV_RVY_V1_0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RvyProfile {
    V0_9_10,
    V1_0,
}

impl RvyProfile {
    pub const DEFAULT: RvyProfile = RvyProfile::V0_9_10;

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

    pub fn parse(word: &[u8]) -> Option<RvyProfile> {
        match word {
            b"rvy-0.9.10" | b"0.9.10" | b":rvy-0.9.10" => Some(RvyProfile::V0_9_10),
            b"rvy-1.0" | b"1.0" | b":rvy-1.0" => Some(RvyProfile::V1_0),
            _ => None,
        }
    }

    pub fn tag(self) -> &'static [u8] {
        match self {
            RvyProfile::V0_9_10 => b"rvy-0.9.10",
            RvyProfile::V1_0 => b"rvy-1.0",
        }
    }
}
