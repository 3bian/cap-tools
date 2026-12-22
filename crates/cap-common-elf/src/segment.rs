// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::error::Error;
use crate::field::Field;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub address: u64,
    pub align: u64,
    pub file_size: u64,
    pub flags: u32,
    pub kind: u32,
    pub memory_size: u64,
    pub offset: u64,
    pub physical: u64,
}

impl Segment {
    pub const DYNAMIC: u32 = 2;
    pub const EXECUTE: u32 = 1;
    pub const GNU_EH_FRAME: u32 = 0x6474_e550;
    pub const GNU_STACK: u32 = 0x6474_e551;
    pub const INTERP: u32 = 3;
    pub const LOAD: u32 = 1;
    pub const NOTE: u32 = 4;
    pub const PHDR: u32 = 6;
    pub const READ: u32 = 4;
    pub const TLS: u32 = 7;
    pub const WRITE: u32 = 2;

    pub fn new(kind: u32, flags: u32) -> Segment {
        Segment {
            address: 0,
            align: 0,
            file_size: 0,
            flags,
            kind,
            memory_size: 0,
            offset: 0,
            physical: 0,
        }
    }

    pub fn read(bits: u32, bytes: &[u8]) -> Segment {
        if bits == 64 {
            Segment {
                kind: Field::get(bytes, 0, 4) as u32,
                flags: Field::get(bytes, 4, 4) as u32,
                offset: Field::get(bytes, 8, 8),
                address: Field::get(bytes, 16, 8),
                physical: Field::get(bytes, 24, 8),
                file_size: Field::get(bytes, 32, 8),
                memory_size: Field::get(bytes, 40, 8),
                align: Field::get(bytes, 48, 8),
            }
        } else {
            Segment {
                kind: Field::get(bytes, 0, 4) as u32,
                offset: Field::get(bytes, 4, 4),
                address: Field::get(bytes, 8, 4),
                physical: Field::get(bytes, 12, 4),
                file_size: Field::get(bytes, 16, 4),
                memory_size: Field::get(bytes, 20, 4),
                flags: Field::get(bytes, 24, 4) as u32,
                align: Field::get(bytes, 28, 4),
            }
        }
    }

    pub fn size(bits: u32) -> usize {
        if bits == 64 { 56 } else { 32 }
    }

    pub fn write(&self, bits: u32, out: &mut [u8]) -> Result<usize, Error> {
        let size = Segment::size(bits);
        if out.len() < size {
            return Err(Error::Limit);
        }
        if bits == 64 {
            Field::set(out, 0, 4, self.kind as u64);
            Field::set(out, 4, 4, self.flags as u64);
            Field::set(out, 8, 8, self.offset);
            Field::set(out, 16, 8, self.address);
            Field::set(out, 24, 8, self.physical);
            Field::set(out, 32, 8, self.file_size);
            Field::set(out, 40, 8, self.memory_size);
            Field::set(out, 48, 8, self.align);
        } else {
            if !Field::fits(self.offset, 4)
                || !Field::fits(self.address, 4)
                || !Field::fits(self.physical, 4)
                || !Field::fits(self.file_size, 4)
                || !Field::fits(self.memory_size, 4)
                || !Field::fits(self.align, 4)
            {
                return Err(Error::Layout);
            }
            Field::set(out, 0, 4, self.kind as u64);
            Field::set(out, 4, 4, self.offset);
            Field::set(out, 8, 4, self.address);
            Field::set(out, 12, 4, self.physical);
            Field::set(out, 16, 4, self.file_size);
            Field::set(out, 20, 4, self.memory_size);
            Field::set(out, 24, 4, self.flags as u64);
            Field::set(out, 28, 4, self.align);
        }
        Ok(size)
    }
}
