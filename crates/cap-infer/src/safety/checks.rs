// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::target::capabilities::Checked;
use cap_common::target::target::Target;

use super::KindCheck;
use super::Safety;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Checks {
    pub bounds: KindCheck,
    pub lifetime: KindCheck,
}

impl Checks {
    pub fn from_target(target: &Target) -> Checks {
        let caps = target.capabilities;
        let kind = match caps.checked {
            Checked::Hardware => KindCheck::Hardware,
            Checked::Software => KindCheck::Software,
            Checked::Erased => KindCheck::None,
        };
        let bounds = if caps.purecap() {
            kind
        } else {
            KindCheck::None
        };
        let lifetime = if caps.purecap() && caps.revokes() {
            kind
        } else {
            KindCheck::None
        };
        Checks { bounds, lifetime }
    }

    pub fn none() -> Checks {
        Checks {
            bounds: KindCheck::None,
            lifetime: KindCheck::None,
        }
    }

    pub fn of(self, safety: Safety) -> KindCheck {
        match safety {
            Safety::Spatial => self.bounds,
            Safety::Temporal => self.lifetime,
            Safety::Raii => KindCheck::None,
        }
    }
}
