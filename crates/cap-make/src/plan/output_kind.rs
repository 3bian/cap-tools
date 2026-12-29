// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OutputKind {
    Archive,
    Compartment,
    Dynamic,
    Elf,
    Firmware,
    Pie,
    Raw,
    Shared,
}

impl OutputKind {
    pub fn extension(self) -> &'static [u8] {
        match self {
            OutputKind::Firmware | OutputKind::Elf | OutputKind::Pie | OutputKind::Dynamic => {
                b".elf"
            }
            OutputKind::Compartment => b".o",
            OutputKind::Shared => b".so",
            OutputKind::Raw => b".bin",
            OutputKind::Archive => b".a",
        }
    }

    pub fn label(self) -> &'static [u8] {
        match self {
            OutputKind::Firmware => b"firmware",
            OutputKind::Compartment => b"compartment",
            OutputKind::Elf => b"elf",
            OutputKind::Pie => b"pie",
            OutputKind::Shared => b"shared",
            OutputKind::Dynamic => b"dynamic",
            OutputKind::Raw => b"raw",
            OutputKind::Archive => b"archive",
        }
    }

    pub fn parse(keyword: &[u8]) -> Option<OutputKind> {
        match keyword {
            b":firmware" => Some(OutputKind::Firmware),
            b":compartment" => Some(OutputKind::Compartment),
            b":elf" => Some(OutputKind::Elf),
            b":pie" => Some(OutputKind::Pie),
            b":shared" => Some(OutputKind::Shared),
            b":dynamic" => Some(OutputKind::Dynamic),
            b":raw" => Some(OutputKind::Raw),
            b":archive" => Some(OutputKind::Archive),
            _ => None,
        }
    }
}
