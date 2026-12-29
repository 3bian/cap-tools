// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::semantics::SemSection;


#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TargetIsa {
    Rv64Imc,
    Rv64Imcy,
    Cheriot,
}

impl TargetIsa {
    pub fn cap_section(self) -> Option<SemSection> {
        match self {
            TargetIsa::Rv64Imc => None,
            TargetIsa::Rv64Imcy => Some(SemSection::Rvy),
            TargetIsa::Cheriot => Some(SemSection::Cheriot),
        }
    }

    pub fn elf_bits(self) -> u32 {
        match self {
            TargetIsa::Cheriot => 32,
            TargetIsa::Rv64Imc | TargetIsa::Rv64Imcy => 64,
        }
    }

    pub fn parse(tok: &[u8]) -> Option<TargetIsa> {
        if tok == b"rv64imc" || tok == b"rv64imac" {
            Some(TargetIsa::Rv64Imc)
        } else if tok == b"rv64imcy" || tok == b"rv64imacy" || tok == b"rvy" {
            Some(TargetIsa::Rv64Imcy)
        } else if tok == b"cheriot" || tok == b"rv32emc_xcheriot" {
            Some(TargetIsa::Cheriot)
        } else {
            None
        }
    }
}
