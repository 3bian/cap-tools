// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::error::Error;
use crate::field::Field;
use crate::relocation_type::RelocationType;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Relocation {
    pub addend: i64,
    pub kind: RelocationType,
    pub offset: u64,
    pub symbol: u32,
}

impl Relocation {
    pub fn new(offset: u64, symbol: u32, kind: RelocationType, addend: i64) -> Relocation {
        Relocation {
            addend,
            kind,
            offset,
            symbol,
        }
    }

    pub fn read(bits: u32, bytes: &[u8]) -> Relocation {
        if bits == 64 {
            let info = Field::get(bytes, 8, 8);
            Relocation {
                offset: Field::get(bytes, 0, 8),
                symbol: (info >> 32) as u32,
                kind: RelocationType::from_number(info as u32),
                addend: Field::get(bytes, 16, 8) as i64,
            }
        } else {
            let info = Field::get(bytes, 4, 4);
            Relocation {
                offset: Field::get(bytes, 0, 4),
                symbol: (info >> 8) as u32,
                kind: RelocationType::from_number((info & 0xff) as u32),
                addend: Field::get(bytes, 8, 4) as u32 as i32 as i64,
            }
        }
    }

    pub fn size(bits: u32) -> usize {
        if bits == 64 { 24 } else { 12 }
    }

    pub fn write(&self, bits: u32, out: &mut [u8]) -> Result<usize, Error> {
        let size = Relocation::size(bits);
        if out.len() < size {
            return Err(Error::Limit);
        }
        let kind = self.kind.number();
        if bits == 64 {
            Field::set(out, 0, 8, self.offset);
            Field::set(out, 8, 8, ((self.symbol as u64) << 32) | kind as u64);
            Field::set(out, 16, 8, self.addend as u64);
        } else {
            let addend_fits = self.addend >= i32::MIN as i64 && self.addend <= u32::MAX as i64;
            if !Field::fits(self.offset, 4)
                || self.symbol > 0xff_ffff
                || kind > 0xff
                || !addend_fits
            {
                return Err(Error::Layout);
            }
            Field::set(out, 0, 4, self.offset);
            Field::set(out, 4, 4, ((self.symbol as u64) << 8) | kind as u64);
            Field::set(out, 8, 4, self.addend as u64);
        }
        Ok(size)
    }
}
