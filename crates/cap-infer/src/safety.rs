// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::target::capabilities::{Checked, Format};
use cap_common::target::target::Target;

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

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Enforcement {
    pub spatial: EnforcedBy,
    pub temporal: EnforcedBy,
    pub raii: EnforcedBy,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KindCheck {
    None,
    Hardware,
    Software,
}

impl KindCheck {
    pub fn is_checked(self) -> bool {
        self != KindCheck::None
    }
}

impl Enforcement {
    pub fn none() -> Enforcement {
        Enforcement {
            spatial: EnforcedBy::None,
            temporal: EnforcedBy::None,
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

    pub fn of(self, safety: Safety) -> EnforcedBy {
        match safety {
            Safety::Spatial => self.spatial,
            Safety::Temporal => self.temporal,
            Safety::Raii => self.raii,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Checks {
    pub bounds: KindCheck,
    pub lifetime: KindCheck,
}

impl Checks {
    pub fn none() -> Checks {
        Checks {
            bounds: KindCheck::None,
            lifetime: KindCheck::None,
        }
    }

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

    pub fn of(self, safety: Safety) -> KindCheck {
        match safety {
            Safety::Spatial => self.bounds,
            Safety::Temporal => self.lifetime,
            Safety::Raii => KindCheck::None,
        }
    }
}
