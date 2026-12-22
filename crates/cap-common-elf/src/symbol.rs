// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::binding::Binding;
use crate::error::Error;
use crate::field::Field;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Symbol {
    pub binding: Binding,
    pub kind: u8,
    pub name: u32,
    pub section: u32,
    pub size: u64,
    pub value: u64,
    pub visibility: u8,
}

impl Symbol {
    pub const ABSOLUTE: u32 = 0xfff1;
    pub const COMMON: u32 = 0xfff2;
    pub const FILE: u8 = 4;
    pub const FUNCTION: u8 = 2;
    pub const NOTYPE: u8 = 0;
    pub const OBJECT: u8 = 1;
    pub const SECTION: u8 = 3;
    pub const TLS: u8 = 6;
    pub const UNDEFINED: u32 = 0;
    pub const VARIANT_CC: u8 = 0x80;
    pub const XINDEX: u32 = 0xffff;
    pub const RESERVED: u32 = 0xff00;

    pub fn new(name: u32, binding: Binding, kind: u8, section: u32, value: u64) -> Symbol {
        Symbol {
            binding,
            kind,
            name,
            section,
            size: 0,
            value,
            visibility: 0,
        }
    }

    pub fn read(bits: u32, bytes: &[u8]) -> Symbol {
        let (info, other, section, value, size) = if bits == 64 {
            (
                bytes[4],
                bytes[5],
                Field::get(bytes, 6, 2),
                Field::get(bytes, 8, 8),
                Field::get(bytes, 16, 8),
            )
        } else {
            (
                bytes[12],
                bytes[13],
                Field::get(bytes, 14, 2),
                Field::get(bytes, 4, 4),
                Field::get(bytes, 8, 4),
            )
        };
        Symbol {
            binding: Binding::from_number(info >> 4),
            kind: info & 0xf,
            name: Field::get(bytes, 0, 4) as u32,
            section: section as u32,
            size,
            value,
            visibility: other,
        }
    }

    pub fn size(bits: u32) -> usize {
        if bits == 64 { 24 } else { 16 }
    }

    pub fn write(&self, bits: u32, out: &mut [u8]) -> Result<usize, Error> {
        let size = Symbol::size(bits);
        if out.len() < size {
            return Err(Error::Limit);
        }
        if self.binding.number() > 0xf || self.kind > 0xf {
            return Err(Error::Layout);
        }
        if self.section >= Symbol::RESERVED
            && self.section != Symbol::ABSOLUTE
            && self.section != Symbol::COMMON
        {
            return Err(Error::Layout);
        }
        let info = (self.binding.number() << 4) | self.kind;
        Field::set(out, 0, 4, self.name as u64);
        if bits == 64 {
            out[4] = info;
            out[5] = self.visibility;
            Field::set(out, 6, 2, self.section as u64);
            Field::set(out, 8, 8, self.value);
            Field::set(out, 16, 8, self.size);
        } else {
            if !Field::fits(self.value, 4) || !Field::fits(self.size, 4) {
                return Err(Error::Layout);
            }
            Field::set(out, 4, 4, self.value);
            Field::set(out, 8, 4, self.size);
            out[12] = info;
            out[13] = self.visibility;
            Field::set(out, 14, 2, self.section as u64);
        }
        Ok(size)
    }
}
