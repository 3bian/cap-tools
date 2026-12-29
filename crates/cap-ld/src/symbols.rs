// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod global;

use cap_common::system::system::System;
use cap_common::text::name::Name;
use cap_common::text::names::Names;
use cap_common::window::store::Store;
pub use global::Global;

pub const ABSOLUTE: u8 = 2;
pub const COMMON: u8 = 3;
pub const DYNAMIC: u8 = 1;
pub const GLOBAL: usize = 72;
pub const IFUNC: u8 = 10;
pub const IN_SECTION: u8 = 1;
pub const LINKER: u8 = 4;
pub const PLT: u8 = 2;
pub const REPORTED: u8 = 4;
pub const SHARED_DEF: u8 = 8;
pub const STRONG_REF: u8 = 1;
pub const UNDEFINED: u8 = 0;
pub const WEAK_REF: u8 = 2;

pub struct Symbols {
    pub names: Names,
    pub table: Store,
}

impl Symbols {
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

    pub fn finish(&mut self, system: &mut System) {
        self.names.finish(system);
        self.table.finish(system);
    }

    pub fn get(&mut self, system: &mut System, id: u32) -> Option<Global> {
        let mut b = [0u8; GLOBAL];
        if self.table.get(system, id as u64, &mut b).is_err() {
            return None;
        }
        Some(Global::read(&b))
    }

    pub fn length(&self) -> u32 {
        self.table.length() as u32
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

    pub fn set(&mut self, system: &mut System, id: u32, g: &Global) -> bool {
        let mut b = [0u8; GLOBAL];
        g.write(&mut b);
        self.table.set(system, id as u64, &b).is_ok()
    }

    pub fn undefined(&mut self, system: &mut System, id: u32) -> bool {
        match self.get(system, id) {
            Some(g) => g.def == UNDEFINED && g.refs & STRONG_REF != 0,
            None => false,
        }
    }
}
