// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// The calling convention: worked out from the ISA, or the rare `--abi`
/// override, a standard psABI name (design D23). Capability pointers come
/// from the target, not from an ABI name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Abi {
    Ilp32,
    Ilp32d,
    Ilp32e,
    Ilp32f,
    Lp64,
    Lp64d,
    Lp64e,
    Lp64f,
}

impl Abi {
    pub fn parse(text: &[u8]) -> Option<Abi> {
        match text {
            b"ilp32" => Some(Abi::Ilp32),
            b"ilp32d" => Some(Abi::Ilp32d),
            b"ilp32e" => Some(Abi::Ilp32e),
            b"ilp32f" => Some(Abi::Ilp32f),
            b"lp64" => Some(Abi::Lp64),
            b"lp64d" => Some(Abi::Lp64d),
            b"lp64e" => Some(Abi::Lp64e),
            b"lp64f" => Some(Abi::Lp64f),
            _ => None,
        }
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            Abi::Ilp32 => b"ilp32",
            Abi::Ilp32d => b"ilp32d",
            Abi::Ilp32e => b"ilp32e",
            Abi::Ilp32f => b"ilp32f",
            Abi::Lp64 => b"lp64",
            Abi::Lp64d => b"lp64d",
            Abi::Lp64e => b"lp64e",
            Abi::Lp64f => b"lp64f",
        }
    }

    pub fn bits(self) -> u32 {
        match self {
            Abi::Ilp32 | Abi::Ilp32d | Abi::Ilp32e | Abi::Ilp32f => 32,
            _ => 64,
        }
    }

    /// Is this an embedded (RV32E/RV64E) ABI?
    pub fn embedded(self) -> bool {
        self == Abi::Ilp32e || self == Abi::Lp64e
    }

    /// The floating-point extension the ABI passes arguments in, if any.
    pub fn float(self) -> Option<&'static [u8]> {
        match self {
            Abi::Ilp32d | Abi::Lp64d => Some(b"d"),
            Abi::Ilp32f | Abi::Lp64f => Some(b"f"),
            _ => None,
        }
    }
}
