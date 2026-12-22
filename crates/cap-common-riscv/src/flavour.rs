// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::target::capabilities::{Checked, Format};
use cap_common::target::target::Target;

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
