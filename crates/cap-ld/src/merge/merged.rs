// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::text::bytes::Bytes;
use cap_common::window::hash_index::{DEFAULT_INDEX_PAGES, HashIndex};
use cap_common::window::store::Store;
use cap_common_elf::field::Field;
use super::MAP_REC;

pub struct Merged {
    pub bytes: Bytes,
    pub index: HashIndex,
    /// Mapping records: `(part: u32, orig_off: u64, new_off: u64, new_part: u32)` -> 24 bytes
    pub map: Store,
    pub active: bool,
}

impl Merged {
    pub fn finish(&mut self, system: &mut System) {
        self.bytes.finish(system);
        self.index.finish(system);
        self.map.finish(system);
    }

    pub fn lookup_offset(
        &mut self,
        system: &mut System,
        part: u32,
        orig_off: u64,
    ) -> Option<(u32, u64)> {
        if !self.active {
            return None;
        }
        let mut i = 0u64;
        let n = self.map.length();
        let mut rec = [0u8; MAP_REC];
        while i < n {
            if self.map.get(system, i, &mut rec).is_err() {
                return None;
            }
            let p = Field::get(&rec, 0, 4) as u32;
            let o = Field::get(&rec, 4, 8);
            if p == part && o == orig_off {
                let new_off = Field::get(&rec, 12, 8);
                let new_part = Field::get(&rec, 20, 4) as u32;
                return Some((new_part, new_off));
            }
            i += 1;
        }
        None
    }

    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Option<Merged> {
        let bytes = Bytes::new(system, directory, pages).ok()?;
        let index = HashIndex::new(system, directory, DEFAULT_INDEX_PAGES).ok()?;
        let map = Store::new(system, directory, MAP_REC, pages).ok()?;
        Some(Merged {
            bytes,
            index,
            map,
            active: false,
        })
    }

    pub(super) fn record_map(
        &mut self,
        system: &mut System,
        part: u32,
        orig_off: u64,
        new_part: u32,
        new_off: u64,
    ) -> bool {
        let mut rec = [0u8; MAP_REC];
        Field::set(&mut rec, 0, 4, part as u64);
        Field::set(&mut rec, 4, 8, orig_off);
        Field::set(&mut rec, 12, 8, new_off);
        Field::set(&mut rec, 20, 4, new_part as u64);
        self.map.add(system, &rec).is_ok()
    }
}
