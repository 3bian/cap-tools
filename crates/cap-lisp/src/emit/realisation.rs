// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::target::capabilities::{Capabilities, Checked, Format};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Realisation {
    Cheriot,
    Rvy,
    SoftY,
    SoftCheriot,
    Plain,
}

impl Realisation {
    pub fn of(capabilities: Capabilities) -> Realisation {
        match (capabilities.format, capabilities.checked) {
            (Format::Cheriot, Checked::Hardware) => Realisation::Cheriot,
            (Format::Y, Checked::Hardware) => Realisation::Rvy,
            (Format::Y, Checked::Software) => Realisation::SoftY,
            (Format::Cheriot, Checked::Software) => Realisation::SoftCheriot,
            _ => Realisation::Plain,
        }
    }

    pub fn index(self) -> usize {
        match self {
            Realisation::Rvy => 0,
            Realisation::Cheriot => 1,
            Realisation::SoftY | Realisation::SoftCheriot => 2,
            Realisation::Plain => 3,
        }
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            Realisation::Rvy => b"rvy",
            Realisation::Cheriot => b"cheriot",
            Realisation::SoftY => b"soft-y",
            Realisation::SoftCheriot => b"soft-cheriot",
            Realisation::Plain => b"none",
        }
    }

    pub fn describe(self) -> &'static [u8] {
        match self {
            Realisation::Rvy => b"RVY",
            Realisation::Cheriot => b"CHERIoT",
            Realisation::SoftY => b"RVY in software (-softcaps: compiler checks)",
            Realisation::SoftCheriot => b"CHERIoT in software (-softcaps: compiler checks)",
            Realisation::Plain => b"plain pointers (capabilities erased)",
        }
    }

    pub fn hardware(self) -> bool {
        self == Realisation::Rvy || self == Realisation::Cheriot
    }

    pub fn soft(self) -> bool {
        self == Realisation::SoftY || self == Realisation::SoftCheriot
    }

    pub fn rules(self) -> Realisation {
        match self {
            Realisation::SoftY => Realisation::Rvy,
            Realisation::SoftCheriot => Realisation::Cheriot,
            r => r,
        }
    }
}
