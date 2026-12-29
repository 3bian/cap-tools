// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::window::store::Store;
use cap_common_elf::field::Field;
use crate::linker::{Linker, Stop};
use super::ENTRY;

pub struct Entries {
    pub table: Store,
}

impl Entries {
    pub(super) fn add(&mut self, linker: &mut Linker, fields: &[u64; 5]) -> Result<(), Stop> {
        let mut b = [0u8; ENTRY];
        let mut k = 0;
        while k < 5 {
            Field::set(&mut b, k * 8, 8, fields[k]);
            k += 1;
        }
        if self.table.add(&mut linker.system, &b).is_err() {
            return Err(linker.window());
        }
        Ok(())
    }

    pub fn finish(&mut self, linker: &mut Linker) {
        self.table.finish(&mut linker.system);
    }

    pub fn get(&mut self, linker: &mut Linker, i: u64) -> Result<[u64; 5], Stop> {
        let mut b = [0u8; ENTRY];
        if self.table.get(&mut linker.system, i, &mut b).is_err() {
            return Err(linker.window());
        }
        Ok([
            Field::get(&b, 0, 8),
            Field::get(&b, 8, 8),
            Field::get(&b, 16, 8),
            Field::get(&b, 24, 8),
            Field::get(&b, 32, 8),
        ])
    }

    pub fn new(linker: &mut Linker) -> Result<Entries, Stop> {
        let dir = linker.dir();
        let d = &dir[..linker.directory_length];
        match Store::new(&mut linker.system, d, ENTRY, linker.pages) {
            Ok(table) => Ok(Entries { table }),
            Err(_) => Err(linker.window()),
        }
    }
}
