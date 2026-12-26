// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::field::Field as Raw;

pub type Ty = u32;

pub const UNKNOWN: Ty = u32::MAX;
pub const INTEGER: Ty = u32::MAX - 1;
pub const DECIMAL: Ty = u32::MAX - 2;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Bool,
    Signed,
    Unsigned,
    Char,
    Float,
    Unit,
    Never,
    Array,
    Slice,
    Tuple,
    Ptr,
    Cap,
    Own,
    Lease,
    Option,
    Fn,
    Interior,
    Uninit,
    Opaque,
    Vector,
    Sealed,
    Record,
    Union,
    Enum,
    Variant,
    Label,
}

const SHAPES: [Shape; 26] = [
    Shape::Bool,
    Shape::Signed,
    Shape::Unsigned,
    Shape::Char,
    Shape::Float,
    Shape::Unit,
    Shape::Never,
    Shape::Array,
    Shape::Slice,
    Shape::Tuple,
    Shape::Ptr,
    Shape::Cap,
    Shape::Own,
    Shape::Lease,
    Shape::Option,
    Shape::Fn,
    Shape::Interior,
    Shape::Uninit,
    Shape::Opaque,
    Shape::Vector,
    Shape::Sealed,
    Shape::Record,
    Shape::Union,
    Shape::Enum,
    Shape::Variant,
    Shape::Label,
];

pub const INFO: usize = 56;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Info {
    pub shape: Shape,
    pub caps: bool,
    pub sized: bool,
    pub complete: bool,
    pub bits: u32,
    pub element: Ty,
    pub fields: u32,
    pub count: u64,
    pub size: u64,
    pub align: u64,
    pub first: u64,
    pub mode: u8,
    pub base: Ty,
    pub regions: u8,
    pub text: bool,
    pub callback: bool,
    pub variadic: bool,
    pub send: u8,
    pub sync: u8,
}

pub const MARKER_AUTO: u8 = 0;
pub const MARKER_YES: u8 = 1;
pub const MARKER_NO: u8 = 2;

pub const READ: u8 = 1;
pub const WRITE: u8 = 2;
pub const ATOM: u8 = 3;
pub const VOLATILE: u8 = 4;

impl Info {
    pub fn new(shape: Shape, size: u64, align: u64) -> Info {
        Info {
            shape,
            caps: false,
            sized: true,
            complete: true,
            bits: 0,
            element: UNKNOWN,
            fields: 0,
            count: 0,
            size,
            align,
            first: 0,
            mode: 0,
            base: UNKNOWN,
            regions: 0,
            text: false,
            callback: false,
            variadic: false,
            send: MARKER_AUTO,
            sync: MARKER_AUTO,
        }
    }

    pub fn write(&self, b: &mut [u8; INFO]) {
        let mut s = 0;
        while s < SHAPES.len() {
            if SHAPES[s] == self.shape {
                b[0] = s as u8;
            }
            s += 1;
        }
        b[1] = self.caps as u8;
        b[2] = self.sized as u8;
        b[3] = self.complete as u8;
        b[4..8].copy_from_slice(&self.bits.to_le_bytes());
        b[8..12].copy_from_slice(&self.element.to_le_bytes());
        b[12..16].copy_from_slice(&self.fields.to_le_bytes());
        b[16..24].copy_from_slice(&self.count.to_le_bytes());
        b[24..32].copy_from_slice(&self.size.to_le_bytes());
        b[32..40].copy_from_slice(&self.align.to_le_bytes());
        b[40..48].copy_from_slice(&self.first.to_le_bytes());
        b[48] = self.mode;
        b[49..53].copy_from_slice(&self.base.to_le_bytes());
        b[53] = self.regions;
        b[54] = self.text as u8;
        b[55] = (self.callback as u8)
            | ((self.variadic as u8) << 1)
            | ((self.send & 3) << 2)
            | ((self.sync & 3) << 4);
    }

    pub fn read(b: &[u8; INFO]) -> Info {
        Info {
            shape: SHAPES[b[0] as usize % SHAPES.len()],
            caps: b[1] != 0,
            sized: b[2] != 0,
            complete: b[3] != 0,
            bits: Raw::get32(b, 4),
            element: Raw::get32(b, 8),
            fields: Raw::get32(b, 12),
            count: Raw::get64(b, 16),
            size: Raw::get64(b, 24),
            align: Raw::get64(b, 32),
            first: Raw::get64(b, 40),
            mode: b[48],
            base: Raw::get32(b, 49),
            regions: b[53],
            text: b[54] != 0,
            callback: (b[55] & 1) != 0,
            variadic: (b[55] & 2) != 0,
            send: (b[55] >> 2) & 3,
            sync: (b[55] >> 4) & 3,
        }
    }

    pub fn integral(&self) -> bool {
        self.shape == Shape::Signed || self.shape == Shape::Unsigned || self.shape == Shape::Char
    }

    pub fn numeric(&self) -> bool {
        self.integral() || self.shape == Shape::Float
    }

    pub fn fits(&self, value: u128, negative: bool) -> bool {
        if (!self.integral() && self.shape != Shape::Bool) || self.bits == 0 {
            return false;
        }
        if self.shape == Shape::Signed {
            let max = 1u128 << (self.bits - 1);
            if negative { value <= max } else { value < max }
        } else {
            let max = if self.bits >= 128 {
                u128::MAX
            } else {
                (1u128 << self.bits) - 1
            };
            !negative && value <= max
        }
    }
}

pub const FIELD: usize = 64;

pub const NO_WORD: u32 = u32::MAX;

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

    pub fn write(&self, b: &mut [u8; FIELD]) {
        b[0..4].copy_from_slice(&self.name.to_le_bytes());
        b[36..40].copy_from_slice(&self.ty.to_le_bytes());
        b[40..48].copy_from_slice(&self.offset.to_le_bytes());
        b[48..52].copy_from_slice(&self.width.to_le_bytes());
        b[52] = self.bitfield as u8;
        b[53] = self.whole as u8;
        b[54] = self.ghost as u8;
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
}
