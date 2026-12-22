// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::text::name::Name;
use cap_common::text::names::Names;
use cap_common::window::store::Store;
use cap_common_elf::field::Field;

use crate::linker::NONE;

pub const GLOBAL: usize = 72;

pub const UNDEFINED: u8 = 0;
pub const IN_SECTION: u8 = 1;
pub const ABSOLUTE: u8 = 2;
pub const COMMON: u8 = 3;
pub const LINKER: u8 = 4;

pub const STRONG_REF: u8 = 1;
pub const WEAK_REF: u8 = 2;

pub const DYNAMIC: u8 = 1;
pub const PLT: u8 = 2;
pub const REPORTED: u8 = 4;
pub const SHARED_DEF: u8 = 8;

pub const IFUNC: u8 = 10;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Global {
    pub def: u8,
    pub binding: u8,
    pub refs: u8,
    pub kind: u8,
    pub visibility: u8,
    pub flags: u8,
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
    pub fn new() -> Global {
        Global {
            def: UNDEFINED,
            binding: 0,
            refs: 0,
            kind: 0,
            visibility: 0,
            flags: 0,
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

    pub fn write(&self, b: &mut [u8]) {
        b[0] = self.def;
        b[1] = self.binding;
        b[2] = self.refs;
        b[3] = self.kind;
        b[4] = self.visibility;
        b[5] = self.flags;
        b[6] = 0;
        b[7] = 0;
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

    pub fn defined(&self) -> bool {
        self.def != UNDEFINED
    }

    pub fn weak(&self) -> bool {
        self.binding == 2
    }

    pub fn hidden(&self) -> bool {
        let v = self.visibility & 3;
        v == 1 || v == 2
    }
}

pub struct Symbols {
    pub names: Names,
    pub table: Store,
}

impl Symbols {
    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Option<Symbols> {
        let names = match Names::new(system, directory, pages) {
            Ok(n) => n,
            Err(_) => return None,
        };
        let table = match Store::new(system, directory, GLOBAL, pages) {
            Ok(t) => t,
            Err(_) => return None,
        };
        Some(Symbols { names, table })
    }

    pub fn add(&mut self, system: &mut System, directory: &[u8], name: &[u8]) -> Option<u32> {
        let id = match self.names.add(system, directory, name) {
            Ok(n) => n.index,
            Err(_) => return None,
        };
        if id as u64 >= self.table.length() {
            let mut b = [0u8; GLOBAL];
            Global::new().write(&mut b);
            if self.table.add(system, &b).is_err() {
                return None;
            }
        }
        Some(id)
    }

    pub fn find(&mut self, system: &mut System, name: &[u8]) -> Option<u32> {
        match self.names.find(system, name) {
            Ok(Some(n)) => Some(n.index),
            _ => None,
        }
    }

    pub fn get(&mut self, system: &mut System, id: u32) -> Option<Global> {
        let mut b = [0u8; GLOBAL];
        if self.table.get(system, id as u64, &mut b).is_err() {
            return None;
        }
        Some(Global::read(&b))
    }

    pub fn set(&mut self, system: &mut System, id: u32, g: &Global) -> bool {
        let mut b = [0u8; GLOBAL];
        g.write(&mut b);
        self.table.set(system, id as u64, &b).is_ok()
    }

    pub fn name(&mut self, system: &mut System, id: u32, out: &mut [u8]) -> usize {
        match self.names.get(system, Name { index: id }, out) {
            Ok(n) => {
                if n > out.len() {
                    out.len()
                } else {
                    n
                }
            }
            Err(_) => 0,
        }
    }

    pub fn length(&self) -> u32 {
        self.table.length() as u32
    }

    pub fn undefined(&mut self, system: &mut System, id: u32) -> bool {
        match self.get(system, id) {
            Some(g) => g.def == UNDEFINED && g.refs & STRONG_REF != 0,
            None => false,
        }
    }

    pub fn finish(&mut self, system: &mut System) {
        self.names.finish(system);
        self.table.finish(system);
    }
}
