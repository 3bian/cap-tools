// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::target::capabilities::Checked;
use cap_common::target::capabilities::Format;
use cap_common::target::target::Target;

use super::Checks;
use super::EnforcedBy;
use super::KindCheck;
use super::Safety;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Enforcement {
    pub spatial: EnforcedBy,
    pub temporal: EnforcedBy,
    pub raii: EnforcedBy,
}

impl Enforcement {
    pub fn from_checks(checks: Checks) -> Enforcement {
        let spatial = match (checks.bounds, checks.lifetime) {
            (KindCheck::Hardware, KindCheck::Hardware) => EnforcedBy::HardwareCheriot,
            (KindCheck::Hardware, _) => EnforcedBy::HardwareY,
            (KindCheck::Software, KindCheck::Software) => EnforcedBy::SoftCheriot,
            (KindCheck::Software, _) => EnforcedBy::SoftY,
            (KindCheck::None, _) => EnforcedBy::None,
        };
        let temporal = match checks.lifetime {
            KindCheck::Hardware => EnforcedBy::HardwareCheriot,
            KindCheck::Software => EnforcedBy::SoftCheriot,
            KindCheck::None => EnforcedBy::None,
        };
        Enforcement {
            spatial,
            temporal,
            raii: EnforcedBy::None,
        }
    }

    pub fn from_target(target: &Target) -> Enforcement {
        let caps = target.capabilities;
        match (caps.format, caps.checked) {
            (Format::Y, Checked::Hardware) => Enforcement {
                spatial: EnforcedBy::HardwareY,
                temporal: EnforcedBy::None,
                raii: EnforcedBy::None,
            },
            (Format::Y, Checked::Software) => Enforcement {
                spatial: EnforcedBy::SoftY,
                temporal: EnforcedBy::None,
                raii: EnforcedBy::None,
            },
            (Format::Cheriot, Checked::Hardware) => Enforcement {
                spatial: EnforcedBy::HardwareCheriot,
                temporal: EnforcedBy::HardwareCheriot,
                raii: EnforcedBy::None,
            },
            (Format::Cheriot, Checked::Software) => Enforcement {
                spatial: EnforcedBy::SoftCheriot,
                temporal: EnforcedBy::SoftCheriot,
                raii: EnforcedBy::None,
            },
            _ => Enforcement::none(),
        }
    }

    pub fn none() -> Enforcement {
        Enforcement {
            spatial: EnforcedBy::None,
            temporal: EnforcedBy::None,
            raii: EnforcedBy::None,
        }
    }

    pub fn of(self, safety: Safety) -> EnforcedBy {
        match safety {
            Safety::Spatial => self.spatial,
            Safety::Temporal => self.temporal,
            Safety::Raii => self.raii,
        }
    }
}
