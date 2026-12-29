// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::machine::CapabilityKind;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum MachineChoice {
    Cheriot,
    Rv32,
    Rv64,
    Rv64y,
}

impl MachineChoice {
    pub fn capabilities(self) -> CapabilityKind {
        match self {
            MachineChoice::Cheriot => CapabilityKind::Cheriot,
            MachineChoice::Rv64y => CapabilityKind::Y,
            MachineChoice::Rv32 | MachineChoice::Rv64 => CapabilityKind::None,
        }
    }

    pub fn illegal_instruction_value(self) -> bool {
        self != MachineChoice::Cheriot
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            MachineChoice::Cheriot => b"cheriot",
            MachineChoice::Rv32 => b"rv32",
            MachineChoice::Rv64 => b"rv64",
            MachineChoice::Rv64y => b"rv64y",
        }
    }

    pub fn timebase(self) -> u64 {
        match self {
            MachineChoice::Cheriot => 1_000_000,
            _ => 10_000_000,
        }
    }

    pub fn timebase_text(self) -> &'static [u8] {
        match self {
            MachineChoice::Cheriot => b"1000000",
            _ => b"10000000",
        }
    }

    pub fn uart_register_spacing(self) -> u64 {
        match self {
            MachineChoice::Cheriot => 4,
            _ => 1,
        }
    }
}
