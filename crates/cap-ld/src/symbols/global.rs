// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_elf::field::Field;
use crate::linker::NONE;
use super::UNDEFINED;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Global {
    pub def: u8,
    pub binding: u8,
    pub refs: u8,
    pub kind: u8,
    pub visibility: u8,
    pub flags: u8,
    pub versym: u16,
    pub object: u32,
    pub section: u32,
    pub value: u64,
    pub size: u64,
    pub align: u64,
    pub address: u64,
    pub dynsym: u32,
    pub symtab: u32,
    pub referrer: u32,
    pub at: u32,
    pub name_at: u32,
    pub dynstr_at: u32,
}

impl Global {
    pub fn defined(&self) -> bool {
        self.def != UNDEFINED
    }

    pub fn hidden(&self) -> bool {
        let v = self.visibility & 3;
        v == 1 || v == 2
    }

    pub fn new() -> Global {
        Global {
            def: UNDEFINED,
            binding: 0,
            refs: 0,
            kind: 0,
            visibility: 0,
            flags: 0,
            versym: 0,
            object: NONE,
            section: 0,
            value: 0,
            size: 0,
            align: 0,
            address: 0,
            dynsym: 0,
            symtab: 0,
            referrer: NONE,
            at: 0,
            name_at: 0,
            dynstr_at: 0,
        }
    }

    pub fn read(b: &[u8]) -> Global {
        Global {
            def: b[0],
            binding: b[1],
            refs: b[2],
            kind: b[3],
            visibility: b[4],
            flags: b[5],
            versym: Field::get(b, 6, 2) as u16,
            object: Field::get(b, 8, 4) as u32,
            section: Field::get(b, 12, 4) as u32,
            value: Field::get(b, 16, 8),
            size: Field::get(b, 24, 8),
            align: Field::get(b, 32, 8),
            address: Field::get(b, 40, 8),
            dynsym: Field::get(b, 48, 4) as u32,
            symtab: Field::get(b, 52, 4) as u32,
            referrer: Field::get(b, 56, 4) as u32,
            at: Field::get(b, 60, 4) as u32,
            name_at: Field::get(b, 64, 4) as u32,
            dynstr_at: Field::get(b, 68, 4) as u32,
        }
    }

    pub fn weak(&self) -> bool {
        self.binding == 2
    }

    pub fn write(&self, b: &mut [u8]) {
        b[0] = self.def;
        b[1] = self.binding;
        b[2] = self.refs;
        b[3] = self.kind;
        b[4] = self.visibility;
        b[5] = self.flags;
        Field::set(b, 6, 2, self.versym as u64);
        Field::set(b, 8, 4, self.object as u64);
        Field::set(b, 12, 4, self.section as u64);
        Field::set(b, 16, 8, self.value);
        Field::set(b, 24, 8, self.size);
        Field::set(b, 32, 8, self.align);
        Field::set(b, 40, 8, self.address);
        Field::set(b, 48, 4, self.dynsym as u64);
        Field::set(b, 52, 4, self.symtab as u64);
        Field::set(b, 56, 4, self.referrer as u64);
        Field::set(b, 60, 4, self.at as u64);
        Field::set(b, 64, 4, self.name_at as u64);
        Field::set(b, 68, 4, self.dynstr_at as u64);
    }
}
