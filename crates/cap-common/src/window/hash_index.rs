// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::error::Error;
use super::page::SIZE;
use super::store::Store;
use crate::system::system::System;
use crate::text::field::Field;

const SLOT_SIZE: usize = 32;
const SLOTS_PER_PAGE: u64 = (SIZE / SLOT_SIZE) as u64;
const MIN_CAPACITY: u64 = SLOTS_PER_PAGE;
const DEFAULT_CAPACITY: u64 = 256;
const DIR_MAX: usize = 1024;

const STATE_EMPTY: u8 = 0;
const STATE_OCCUPIED: u8 = 1;
const STATE_TOMBSTONE: u8 = 2;

pub const DEFAULT_INDEX_PAGES: u32 = 8;

pub fn mix64(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

pub fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
        i += 1;
    }
    mix64(h)
}

pub fn hash_u64(key: u64) -> u64 {
    mix64(key.wrapping_add(0x9e37_79b9_7f4a_7c15))
}

pub fn hash_u32(key: u32) -> u64 {
    hash_u64(key as u64)
}

fn next_power_of_two(n: u64) -> u64 {
    let mut cap = MIN_CAPACITY;
    while cap < n {
        match cap.checked_mul(2) {
            Some(next) => cap = next,
            None => return cap,
        }
    }
    cap
}

fn allocate_pages(store: &mut Store, system: &mut System, page_count: u64) -> Result<(), Error> {
    let mut p = 0;
    while p < page_count {
        store.page(system, p, true)?;
        p += 1;
    }
    Ok(())
}

fn encode_slot(key_hash: u64, tag: u64, value: u64, state: u8) -> [u8; SLOT_SIZE] {
    let mut rec = [0u8; SLOT_SIZE];
    Field::put64(&mut rec, 0, key_hash);
    Field::put64(&mut rec, 8, tag);
    Field::put64(&mut rec, 16, value);
    rec[24] = state;
    rec
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct HashProbe {
    slot: u64,
    remaining: u64,
}

pub struct HashIndex {
    slots: Store,
    capacity: u64,
    len: u64,
    used: u64,
    pages: u32,
    dir: [u8; DIR_MAX],
    dir_len: usize,
}

impl HashIndex {
    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Result<HashIndex, Error> {
        HashIndex::with_capacity(system, directory, DEFAULT_CAPACITY, pages)
    }

    pub fn with_capacity(
        system: &mut System,
        directory: &[u8],
        initial_capacity: u64,
        pages: u32,
    ) -> Result<HashIndex, Error> {
        if directory.len() > DIR_MAX {
            return Err(Error::Beyond);
        }
        let capacity = next_power_of_two(initial_capacity);
        let mut slots = Store::new(system, directory, SLOT_SIZE, pages)?;
        if let Err(e) = allocate_pages(&mut slots, system, capacity / SLOTS_PER_PAGE) {
            slots.finish(system);
            return Err(e);
        }
        let mut dir = [0u8; DIR_MAX];
        dir[..directory.len()].copy_from_slice(directory);
        Ok(HashIndex {
            slots,
            capacity,
            len: 0,
            used: 0,
            pages,
            dir,
            dir_len: directory.len(),
        })
    }

    fn slot_start(&self, key_hash: u64) -> u64 {
        mix64(key_hash) & (self.capacity - 1)
    }

    fn should_rehash(&self) -> bool {
        (self.used + 1).saturating_mul(10) >= self.capacity.saturating_mul(7)
    }

    fn rehash(&mut self, system: &mut System) -> Result<(), Error> {
        let new_capacity = if self.len.saturating_mul(10) >= self.capacity.saturating_mul(5) {
            match self.capacity.checked_mul(2) {
                Some(next) => next,
                None => return Err(Error::Beyond),
            }
        } else {
            self.capacity
        };
        let mut next_store = Store::new(system, &self.dir[..self.dir_len], SLOT_SIZE, self.pages)?;
        if let Err(e) = allocate_pages(&mut next_store, system, new_capacity / SLOTS_PER_PAGE) {
            next_store.finish(system);
            return Err(e);
        }
        let mask = new_capacity - 1;
        let mut old_idx = 0u64;
        let mut rec = [0u8; SLOT_SIZE];
        let mut probe_rec = [0u8; SLOT_SIZE];
        while old_idx < self.capacity {
            if let Err(e) = self.slots.get(system, old_idx, &mut rec) {
                next_store.finish(system);
                return Err(e);
            }
            if rec[24] == STATE_OCCUPIED {
                let key_hash = Field::get64(&rec, 0);
                let mut dst = mix64(key_hash) & mask;
                loop {
                    if let Err(e) = next_store.get(system, dst, &mut probe_rec) {
                        next_store.finish(system);
                        return Err(e);
                    }
                    if probe_rec[24] == STATE_EMPTY {
                        if let Err(e) = next_store.set(system, dst, &rec) {
                            next_store.finish(system);
                            return Err(e);
                        }
                        break;
                    }
                    dst = (dst + 1) & mask;
                }
            }
            old_idx += 1;
        }
        self.slots.finish(system);
        self.slots = next_store;
        self.capacity = new_capacity;
        self.used = self.len;
        Ok(())
    }

    pub fn insert(
        &mut self,
        system: &mut System,
        key_hash: u64,
        tag: u64,
        value: u64,
    ) -> Result<Option<u64>, Error> {
        if self.should_rehash() {
            self.rehash(system)?;
        }
        let mask = self.capacity - 1;
        let mut idx = self.slot_start(key_hash);
        let mut first_tombstone: Option<u64> = None;
        let mut steps = 0u64;
        let mut rec = [0u8; SLOT_SIZE];
        while steps < self.capacity {
            self.slots.get(system, idx, &mut rec)?;
            let state = rec[24];
            if state == STATE_EMPTY {
                let target = match first_tombstone {
                    Some(t) => t,
                    None => {
                        self.used += 1;
                        idx
                    }
                };
                let entry = encode_slot(key_hash, tag, value, STATE_OCCUPIED);
                self.slots.set(system, target, &entry)?;
                self.len += 1;
                return Ok(None);
            }
            if state == STATE_OCCUPIED {
                if Field::get64(&rec, 0) == key_hash && Field::get64(&rec, 8) == tag {
                    let prev = Field::get64(&rec, 16);
                    let entry = encode_slot(key_hash, tag, value, STATE_OCCUPIED);
                    self.slots.set(system, idx, &entry)?;
                    return Ok(Some(prev));
                }
            } else if state == STATE_TOMBSTONE && first_tombstone.is_none() {
                first_tombstone = Some(idx);
            }
            idx = (idx + 1) & mask;
            steps += 1;
        }
        if let Some(target) = first_tombstone {
            let entry = encode_slot(key_hash, tag, value, STATE_OCCUPIED);
            self.slots.set(system, target, &entry)?;
            self.len += 1;
            return Ok(None);
        }
        Err(Error::Beyond)
    }

    pub fn get(
        &mut self,
        system: &mut System,
        key_hash: u64,
        tag: u64,
    ) -> Result<Option<u64>, Error> {
        let mask = self.capacity - 1;
        let mut idx = self.slot_start(key_hash);
        let mut steps = 0u64;
        let mut rec = [0u8; SLOT_SIZE];
        while steps < self.capacity {
            self.slots.get(system, idx, &mut rec)?;
            let state = rec[24];
            if state == STATE_EMPTY {
                return Ok(None);
            }
            if state == STATE_OCCUPIED
                && Field::get64(&rec, 0) == key_hash
                && Field::get64(&rec, 8) == tag
            {
                return Ok(Some(Field::get64(&rec, 16)));
            }
            idx = (idx + 1) & mask;
            steps += 1;
        }
        Ok(None)
    }

    pub fn remove(
        &mut self,
        system: &mut System,
        key_hash: u64,
        tag: u64,
    ) -> Result<Option<u64>, Error> {
        let mask = self.capacity - 1;
        let mut idx = self.slot_start(key_hash);
        let mut steps = 0u64;
        let mut rec = [0u8; SLOT_SIZE];
        while steps < self.capacity {
            self.slots.get(system, idx, &mut rec)?;
            let state = rec[24];
            if state == STATE_EMPTY {
                return Ok(None);
            }
            if state == STATE_OCCUPIED
                && Field::get64(&rec, 0) == key_hash
                && Field::get64(&rec, 8) == tag
            {
                let prev = Field::get64(&rec, 16);
                let tomb = encode_slot(0, 0, 0, STATE_TOMBSTONE);
                self.slots.set(system, idx, &tomb)?;
                self.len -= 1;
                return Ok(Some(prev));
            }
            idx = (idx + 1) & mask;
            steps += 1;
        }
        Ok(None)
    }

    pub fn probe(&self, key_hash: u64) -> HashProbe {
        HashProbe {
            slot: self.slot_start(key_hash),
            remaining: self.capacity,
        }
    }

    pub fn probe_next(
        &mut self,
        system: &mut System,
        key_hash: u64,
        probe: &mut HashProbe,
    ) -> Result<Option<(u64, u64)>, Error> {
        let mask = self.capacity - 1;
        let mut rec = [0u8; SLOT_SIZE];
        while probe.remaining > 0 {
            let idx = probe.slot;
            probe.slot = (idx + 1) & mask;
            probe.remaining -= 1;
            self.slots.get(system, idx, &mut rec)?;
            let state = rec[24];
            if state == STATE_EMPTY {
                probe.remaining = 0;
                return Ok(None);
            }
            if state == STATE_OCCUPIED && Field::get64(&rec, 0) == key_hash {
                return Ok(Some((Field::get64(&rec, 8), Field::get64(&rec, 16))));
            }
        }
        Ok(None)
    }

    pub fn insert_u64(
        &mut self,
        system: &mut System,
        key: u64,
        value: u64,
    ) -> Result<Option<u64>, Error> {
        self.insert(system, hash_u64(key), key, value)
    }

    pub fn get_u64(&mut self, system: &mut System, key: u64) -> Result<Option<u64>, Error> {
        self.get(system, hash_u64(key), key)
    }

    pub fn remove_u64(&mut self, system: &mut System, key: u64) -> Result<Option<u64>, Error> {
        self.remove(system, hash_u64(key), key)
    }

    pub fn insert_u32(
        &mut self,
        system: &mut System,
        key: u32,
        value: u64,
    ) -> Result<Option<u64>, Error> {
        self.insert(system, hash_u32(key), key as u64, value)
    }

    pub fn get_u32(&mut self, system: &mut System, key: u32) -> Result<Option<u64>, Error> {
        self.get(system, hash_u32(key), key as u64)
    }

    pub fn remove_u32(&mut self, system: &mut System, key: u32) -> Result<Option<u64>, Error> {
        self.remove(system, hash_u32(key), key as u64)
    }

    pub fn clear(&mut self, system: &mut System) -> Result<(), Error> {
        let page_count = self.capacity / SLOTS_PER_PAGE;
        let mut p = 0;
        while p < page_count {
            let page = self.slots.page(system, p, true)?;
            page.clear();
            page.set_length(SIZE);
            page.set_dirty(true);
            p += 1;
        }
        self.len = 0;
        self.used = 0;
        Ok(())
    }

    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn capacity(&self) -> u64 {
        self.capacity
    }

    pub fn finish(&mut self, system: &mut System) {
        self.slots.finish(system);
        self.len = 0;
        self.used = 0;
    }
}
