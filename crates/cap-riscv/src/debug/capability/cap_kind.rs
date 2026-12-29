// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::CHERIOT_ENTRY_BYTES;
use super::RVY_ENTRY_BYTES;
use super::contains;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum CapKind {
    None,
    Rv64y,
    Cheriot,
}

impl CapKind {
    pub fn entry_bytes(self) -> usize {
        match self {
            CapKind::Rv64y => RVY_ENTRY_BYTES,
            CapKind::Cheriot => CHERIOT_ENTRY_BYTES,
            CapKind::None => 0,
        }
    }

    pub fn from_format(format: &[u8]) -> CapKind {
        if format == b"rvy" {
            CapKind::Rv64y
        } else if format == b"cheriot" {
            CapKind::Cheriot
        } else {
            CapKind::None
        }
    }

    pub fn from_isa(isa: &[u8]) -> CapKind {
        if contains(isa, b"xcheriot") {
            return CapKind::Cheriot;
        }
        if isa.len() > 4 && &isa[..4] == b"rv64" {
            let mut i = 4;
            while i < isa.len() && isa[i] != b'_' && isa[i] != b'-' {
                if isa[i] == b'y' {
                    return CapKind::Rv64y;
                }
                i += 1;
            }
        }
        CapKind::None
    }

    pub fn gpr_count(self, embedded: bool) -> usize {
        match self {
            CapKind::Rv64y => 32,
            CapKind::Cheriot => {
                if embedded {
                    16
                } else {
                    32
                }
            }
            CapKind::None => 0,
        }
    }

    pub fn total_count(self, embedded: bool) -> usize {
        match self {
            CapKind::Rv64y => 34, // c0..c31, pcc, ddc
            CapKind::Cheriot => self.gpr_count(embedded) + 5, // c0..cN, pcc, mtcc, mtdc, mepcc, mscratchc
            CapKind::None => 0,
        }
    }

    pub fn type_name(self) -> &'static [u8] {
        match self {
            CapKind::Rv64y => b"rv64y_capability",
            CapKind::Cheriot => b"cheriot_capability",
            CapKind::None => b"capability",
        }
    }
}
