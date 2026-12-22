// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::safety::KindCheck;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Proven,
    Capability,
    SoftCapability,
    Unproven,
    Violation,
}

impl Verdict {
    pub fn name(self) -> &'static [u8] {
        match self {
            Verdict::Proven => b"proven",
            Verdict::Capability => b"capability",
            Verdict::SoftCapability => b"soft-capability",
            Verdict::Unproven => b"unproven",
            Verdict::Violation => b"violation",
        }
    }

    pub fn code(self) -> u8 {
        match self {
            Verdict::Proven => 0,
            Verdict::Capability => 1,
            Verdict::SoftCapability => 2,
            Verdict::Unproven => 3,
            Verdict::Violation => 4,
        }
    }

    pub fn from_code(c: u8) -> Verdict {
        match c {
            0 => Verdict::Proven,
            1 => Verdict::Capability,
            2 => Verdict::SoftCapability,
            3 => Verdict::Unproven,
            _ => Verdict::Violation,
        }
    }

    pub fn checked(check: KindCheck) -> Verdict {
        match check {
            KindCheck::Hardware => Verdict::Capability,
            KindCheck::Software => Verdict::SoftCapability,
            KindCheck::None => Verdict::Unproven,
        }
    }

    pub fn worst(self, other: Verdict) -> Verdict {
        match (self, other) {
            (Verdict::Violation, _) | (_, Verdict::Violation) => Verdict::Violation,
            (Verdict::Unproven, _) | (_, Verdict::Unproven) => Verdict::Unproven,
            (Verdict::SoftCapability, _) | (_, Verdict::SoftCapability) => Verdict::SoftCapability,
            (Verdict::Capability, _) | (_, Verdict::Capability) => Verdict::Capability,
            _ => Verdict::Proven,
        }
    }
}
