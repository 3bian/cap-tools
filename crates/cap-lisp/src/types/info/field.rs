// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::field::Field as Raw;

use super::FIELD;
use super::Ty;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Field {
    pub name: u32,
    pub ty: Ty,
    pub offset: u64,
    pub width: u32,
    pub bitfield: bool,
    pub whole: bool,
    pub ghost: bool,
}

impl Field {
    pub fn new(name: u32, ty: Ty) -> Field {
        Field {
            name,
            ty,
            offset: 0,
            width: 0,
            bitfield: false,
            whole: false,
            ghost: false,
        }
    }

    pub fn read(b: &[u8; FIELD]) -> Field {
        Field {
            name: Raw::get32(b, 0),
            ty: Raw::get32(b, 36),
            offset: Raw::get64(b, 40),
            width: Raw::get32(b, 48),
            bitfield: b[52] != 0,
            whole: b[53] != 0,
            ghost: b[54] != 0,
        }
    }

    pub fn write(&self, b: &mut [u8; FIELD]) {
        b[0..4].copy_from_slice(&self.name.to_le_bytes());
        b[36..40].copy_from_slice(&self.ty.to_le_bytes());
        b[40..48].copy_from_slice(&self.offset.to_le_bytes());
        b[48..52].copy_from_slice(&self.width.to_le_bytes());
        b[52] = self.bitfield as u8;
        b[53] = self.whole as u8;
        b[54] = self.ghost as u8;
    }
}
