// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_elf::field::Field;
use cap_common_elf::flags::Flags;
use cap_common_elf::section_type::SectionType;
use crate::linker::{Linker, NONE, Stop};
use crate::part::Part;

pub const BUILD_ID: u8 = 11;
pub const CAP_RELOCS: u8 = 10;
pub const DYNAMIC: u8 = 6;
pub const DYNSTR: u8 = 8;
pub const DYNSYM: u8 = 7;
pub const EH_FRAME_HDR: u8 = 13;
pub const GNU_VERDEF: u8 = 15;
pub const GNU_VERNEED: u8 = 16;
pub const GNU_VERSYM: u8 = 14;
pub const GOT: u8 = 1;
pub const GOT_PLT: u8 = 3;
pub const HASH: u8 = 9;
pub const INPUTS: u8 = 0;
pub const INTERP: u8 = 12;
pub const OUTPUT: usize = 128;
pub const PLT: u8 = 2;
pub const RELA_DYN: u8 = 4;
pub const RELA_PLT: u8 = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Section {
    pub kind: u32,
    pub flags: u64,
    pub size: u64,
    pub align: u64,
    pub address: u64,
    pub offset: u64,
    pub first: u32,
    pub last: u32,
    pub index: u32,
    pub synthetic: u8,
    pub fixed: bool,
    pub start: u64,
    pub relocations: u64,
    pub name: u32,
    pub entry_size: u64,
    pub segment: u32,
    pub rela: u32,
    pub symbol: u32,
    pub rela_name: u32,
}

impl Linker {
    pub fn add_to_section(&mut self, id: u32, index: u32) -> Result<(), Stop> {
        let mut s = self.section(id)?;
        let mut p: Part = self.part(index)?;
        let align = if p.align == 0 { 1 } else { p.align };
        p.at = cap_common::text::number::align_up(s.size, align);
        p.output = id;
        p.next = NONE;
        s.size = p.at + p.size;
        if align > s.align {
            s.align = align;
        }
        if s.kind == SectionType::Nobits.number() && p.kind != SectionType::Nobits.number() {
            s.kind = p.kind;
        }
        s.flags |= p.flags & !Flags::GROUP;
        if s.first == NONE {
            s.first = index;
        } else {
            let mut last = self.part(s.last)?;
            last.next = index;
            self.set_part(s.last, &last)?;
        }
        s.last = index;
        self.set_part(index, &p)?;
        self.set_section(id, &s)
    }
}

impl Section {
    pub fn alloc(&self) -> bool {
        self.flags & Flags::ALLOC != 0
    }

    pub fn new(kind: u32, flags: u64, align: u64, synthetic: u8) -> Section {
        Section {
            kind,
            flags,
            size: 0,
            align: if align == 0 { 1 } else { align },
            address: 0,
            offset: 0,
            first: NONE,
            last: NONE,
            index: 0,
            synthetic,
            fixed: false,
            start: 0,
            relocations: 0,
            name: 0,
            entry_size: 0,
            segment: NONE,
            rela: 0,
            symbol: 0,
            rela_name: 0,
        }
    }

    pub fn nobits(&self) -> bool {
        self.kind == SectionType::Nobits.number()
    }

    pub fn read(b: &[u8]) -> Section {
        Section {
            kind: Field::get(b, 0, 4) as u32,
            flags: Field::get(b, 8, 8),
            size: Field::get(b, 16, 8),
            align: Field::get(b, 24, 8),
            address: Field::get(b, 32, 8),
            offset: Field::get(b, 40, 8),
            first: Field::get(b, 48, 4) as u32,
            last: Field::get(b, 52, 4) as u32,
            index: Field::get(b, 56, 4) as u32,
            synthetic: b[60],
            fixed: b[61] != 0,
            start: Field::get(b, 64, 8),
            relocations: Field::get(b, 72, 8),
            name: Field::get(b, 80, 4) as u32,
            entry_size: Field::get(b, 84, 8),
            segment: Field::get(b, 92, 4) as u32,
            rela: Field::get(b, 96, 4) as u32,
            symbol: Field::get(b, 100, 4) as u32,
            rela_name: Field::get(b, 104, 4) as u32,
        }
    }

    pub fn write(&self, b: &mut [u8]) {
        Field::set(b, 0, 4, self.kind as u64);
        Field::set(b, 4, 4, 0);
        Field::set(b, 8, 8, self.flags);
        Field::set(b, 16, 8, self.size);
        Field::set(b, 24, 8, self.align);
        Field::set(b, 32, 8, self.address);
        Field::set(b, 40, 8, self.offset);
        Field::set(b, 48, 4, self.first as u64);
        Field::set(b, 52, 4, self.last as u64);
        Field::set(b, 56, 4, self.index as u64);
        b[60] = self.synthetic;
        b[61] = self.fixed as u8;
        b[62] = 0;
        b[63] = 0;
        Field::set(b, 64, 8, self.start);
        Field::set(b, 72, 8, self.relocations);
        Field::set(b, 80, 4, self.name as u64);
        Field::set(b, 84, 8, self.entry_size);
        Field::set(b, 92, 4, self.segment as u64);
        Field::set(b, 96, 4, self.rela as u64);
        Field::set(b, 100, 4, self.symbol as u64);
        Field::set(b, 104, 4, self.rela_name as u64);
    }
}
