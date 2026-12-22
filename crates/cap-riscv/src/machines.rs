// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::error::Error;
use crate::isa::Extension;
use crate::isa::Isa;
use crate::isa::Xlen;
use crate::machine::CapabilityKind;

pub const ABOUT: &[u8] = b"Run firmware on a RISC-V machine: RV32, RV64, RV64Y or CHERIoT";
pub const DEFAULT_TARGET: &[u8] = b"rv32imc_zicsr_zifencei";
pub const PROGRAM: &[u8] = b"cap-riscv";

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

fn starts_without_case(text: &[u8], prefix: &[u8]) -> bool {
    if text.len() < prefix.len() {
        return false;
    }
    let mut at = 0;
    while at < prefix.len() {
        if text[at].to_ascii_lowercase() != prefix[at] {
            return false;
        }
        at += 1;
    }
    true
}

fn contains_without_case(text: &[u8], part: &[u8]) -> bool {
    let mut at = 0;
    while at + part.len() <= text.len() {
        if starts_without_case(&text[at..], part) {
            return true;
        }
        at += 1;
    }
    false
}

pub fn privileges<'a>(arguments: &[&'a [u8]]) -> &'a [u8] {
    let mut privileges: Option<&'a [u8]> = None;
    let mut sbi = false;
    let mut index = 0;
    while index < arguments.len() {
        let argument = arguments[index];
        if argument == b"--" {
            break;
        }
        if argument == b"--privileges" {
            if index + 1 < arguments.len() {
                privileges = Some(arguments[index + 1]);
            }
        } else if argument.starts_with(b"--privileges=") {
            privileges = Some(&argument[13..]);
        } else if argument == b"--sbi" {
            sbi = true;
        }
        index += 1;
    }
    match privileges {
        Some(value) => value,
        None if sbi => b"msu",
        None => b"m",
    }
}

pub fn choose(arguments: &[&[u8]]) -> MachineChoice {
    let mut target: Option<&[u8]> = None;
    let privileges = privileges(arguments);
    let mut index = 0;
    while index < arguments.len() {
        let argument = arguments[index];
        if argument == b"--" {
            break;
        }
        if argument == b"--target" {
            target = if index + 1 < arguments.len() {
                Some(arguments[index + 1])
            } else {
                None
            };
        } else if argument.starts_with(b"--target=") {
            target = Some(&argument[9..]);
        }
        index += 1;
    }
    let text = match target {
        Some(text) => text,
        None => return MachineChoice::Rv32,
    };
    match Isa::parse_target(text, privileges) {
        Ok(isa) => {
            if isa.has(Extension::Xcheriot) {
                MachineChoice::Cheriot
            } else if isa.has(Extension::Y) {
                MachineChoice::Rv64y
            } else if isa.xlen == Xlen::Rv64 {
                MachineChoice::Rv64
            } else {
                MachineChoice::Rv32
            }
        }
        Err(_) => {
            if contains_without_case(text, b"xcheriot") {
                MachineChoice::Cheriot
            } else if starts_without_case(text, b"rv64") {
                MachineChoice::Rv64
            } else {
                MachineChoice::Rv32
            }
        }
    }
}

pub fn refuse_isa(arguments: &[&[u8]]) -> Result<(), Error> {
    let mut index = 0;
    while index < arguments.len() {
        let argument = arguments[index];
        if argument == b"--" {
            break;
        }
        let value: Option<&[u8]> = if argument == b"--isa" {
            if index + 1 < arguments.len() {
                Some(arguments[index + 1])
            } else {
                Some(b"ISA")
            }
        } else if argument.starts_with(b"--isa=") {
            Some(&argument[6..])
        } else {
            None
        };
        if let Some(value) = value {
            return Err(
                Error::refused(b"unexpected argument '--isa' found").with_help(
                    crate::error::Phrase::of(&[
                        b"the ISA is now `--target`: give `--target ",
                        value,
                        b"`",
                    ])
                    .bytes(),
                ),
            );
        }
        index += 1;
    }
    Ok(())
}
