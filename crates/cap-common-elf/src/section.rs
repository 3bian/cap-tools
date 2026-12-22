// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::error::Error;
use crate::field::Field;
use crate::flags::Flags;
use crate::section_type::SectionType;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Section {
    pub address: u64,
    pub align: u64,
    pub entry_size: u64,
    pub flags: Flags,
    pub info: u32,
    pub kind: SectionType,
    pub link: u32,
    pub name: u32,
    pub offset: u64,
    pub size: u64,
}

impl Section {
    pub fn new(name: u32, kind: SectionType, flags: Flags, size: u64, align: u64) -> Section {
        Section {
            address: 0,
            align,
            entry_size: 0,
            flags,
            info: 0,
            kind,
            link: 0,
            name,
            offset: 0,
            size,
        }
    }

    pub fn read(bits: u32, bytes: &[u8]) -> Section {
        let w = if bits == 64 { 8 } else { 4 };
        Section {
            name: Field::get(bytes, 0, 4) as u32,
            kind: SectionType::from_number(Field::get(bytes, 4, 4) as u32),
            flags: Flags::new(Field::get(bytes, 8, w)),
            address: Field::get(bytes, 8 + w, w),
            offset: Field::get(bytes, 8 + 2 * w, w),
            size: Field::get(bytes, 8 + 3 * w, w),
            link: Field::get(bytes, 8 + 4 * w, 4) as u32,
            info: Field::get(bytes, 12 + 4 * w, 4) as u32,
            align: Field::get(bytes, 16 + 4 * w, w),
            entry_size: Field::get(bytes, 16 + 5 * w, w),
        }
    }

    pub fn size(bits: u32) -> usize {
        if bits == 64 { 64 } else { 40 }
    }

    pub fn write(&self, bits: u32, out: &mut [u8]) -> Result<usize, Error> {
        let size = Section::size(bits);
        if out.len() < size {
            return Err(Error::Limit);
        }
        let w = if bits == 64 { 8 } else { 4 };
        if !Field::fits(self.flags.bits, w)
            || !Field::fits(self.address, w)
            || !Field::fits(self.offset, w)
            || !Field::fits(self.size, w)
            || !Field::fits(self.align, w)
            || !Field::fits(self.entry_size, w)
        {
            return Err(Error::Layout);
        }
        Field::set(out, 0, 4, self.name as u64);
        Field::set(out, 4, 4, self.kind.number() as u64);
        Field::set(out, 8, w, self.flags.bits);
        Field::set(out, 8 + w, w, self.address);
        Field::set(out, 8 + 2 * w, w, self.offset);
        Field::set(out, 8 + 3 * w, w, self.size);
        Field::set(out, 8 + 4 * w, 4, self.link as u64);
        Field::set(out, 12 + 4 * w, 4, self.info as u64);
        Field::set(out, 16 + 4 * w, w, self.align);
        Field::set(out, 16 + 5 * w, w, self.entry_size);
        Ok(size)
    }
}
