// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// The base ISA: RV64Y when the target has Y in hardware.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Base {
    Rv32e,
    Rv32i,
    Rv32y,
    Rv64e,
    Rv64i,
    Rv64y,
}

impl Base {
    pub fn bits(self) -> u32 {
        match self {
            Base::Rv32e | Base::Rv32i | Base::Rv32y => 32,
            _ => 64,
        }
    }

    pub fn embedded(self) -> bool {
        self == Base::Rv32e || self == Base::Rv64e
    }
}
