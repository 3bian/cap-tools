// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::file::File;
use cap_common::system::region;
use cap_common::system::system::System;

use super::BLOCK_SIZE;
use super::OVERLAY_START;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct CardStorage {
    pub(super) blocks: u64,
    pub(super) file: Option<File>,
    pub(super) region: Option<u32>,
    pub(super) overlay: Option<u32>,
    pub(super) overlay_capacity: usize,
    pub(super) overlay_count: usize,
}

impl CardStorage {
    pub fn block_count(&self) -> u64 {
        self.blocks
    }

    pub fn file(file: File, blocks: u64) -> CardStorage {
        CardStorage {
            blocks,
            file: Some(file),
            region: None,
            overlay: None,
            overlay_capacity: 0,
            overlay_count: 0,
        }
    }

    pub fn memory(blocks: u64) -> Option<CardStorage> {
        let region = region::create(blocks as usize * BLOCK_SIZE)?;
        Some(CardStorage {
            blocks,
            file: None,
            region: Some(region),
            overlay: None,
            overlay_capacity: 0,
            overlay_count: 0,
        })
    }

    pub fn read_block(&mut self, system: &mut System, block: u64, bytes: &mut [u8]) -> bool {
        if let Some(overlay) = self.overlay {
            let (entry, found) = CardStorage::overlay_entry(overlay, self.overlay_capacity, block);
            if found {
                let at = self.overlay_capacity * 8 + entry * BLOCK_SIZE;
                return region::read(overlay, at, bytes) == bytes.len();
            }
        }
        if let Some(region) = self.region {
            return region::read(region, block as usize * BLOCK_SIZE, bytes) == bytes.len();
        }
        let file = match self.file {
            Some(file) => file,
            None => return false,
        };
        if system.seek(file, block * BLOCK_SIZE as u64).is_err() {
            return false;
        }
        let mut got = 0;
        while got < bytes.len() {
            match system.read(file, &mut bytes[got..]) {
                Ok(0) => return false,
                Ok(count) => got += count,
                Err(_) => return false,
            }
        }
        true
    }

    pub fn region(&self) -> Option<u32> {
        self.region
    }

    pub fn release(&mut self) {
        if let Some(region) = self.region {
            region::free(region);
        }
        self.region = None;
        if let Some(overlay) = self.overlay {
            region::free(overlay);
        }
        self.overlay = None;
    }

    pub fn snapshot(file: File, blocks: u64) -> Option<CardStorage> {
        let overlay = CardStorage::overlay_region(OVERLAY_START)?;
        Some(CardStorage {
            blocks,
            file: Some(file),
            region: None,
            overlay: Some(overlay),
            overlay_capacity: OVERLAY_START,
            overlay_count: 0,
        })
    }

    pub fn write_block(&mut self, system: &mut System, block: u64, bytes: &[u8]) -> bool {
        if self.overlay.is_some() {
            if (self.overlay_count + 1) * 4 > self.overlay_capacity * 3 && !self.grow_overlay() {
                return false;
            }
            let overlay = match self.overlay {
                Some(overlay) => overlay,
                None => return false,
            };
            let (entry, found) = CardStorage::overlay_entry(overlay, self.overlay_capacity, block);
            if !found {
                region::store(overlay, entry * 8, 8, block + 1);
                self.overlay_count += 1;
            }
            let at = self.overlay_capacity * 8 + entry * BLOCK_SIZE;
            return region::write(overlay, at, bytes) == bytes.len();
        }
        if let Some(region) = self.region {
            return region::write(region, block as usize * BLOCK_SIZE, bytes) == bytes.len();
        }
        let file = match self.file {
            Some(file) => file,
            None => return false,
        };
        if system.seek(file, block * BLOCK_SIZE as u64).is_err() {
            return false;
        }
        system.write(file, bytes).is_ok()
    }

    pub(super) fn grow_overlay(&mut self) -> bool {
        let old = match self.overlay {
            Some(old) => old,
            None => return false,
        };
        let capacity = self.overlay_capacity * 2;
        let new = match CardStorage::overlay_region(capacity) {
            Some(new) => new,
            None => return false,
        };
        let mut block = [0u8; BLOCK_SIZE];
        let mut entry = 0;
        while entry < self.overlay_capacity {
            let key = region::load(old, entry * 8, 8);
            if key != 0 {
                region::read(
                    old,
                    self.overlay_capacity * 8 + entry * BLOCK_SIZE,
                    &mut block,
                );
                let (to, _) = CardStorage::overlay_entry(new, capacity, key - 1);
                region::store(new, to * 8, 8, key);
                region::write(new, capacity * 8 + to * BLOCK_SIZE, &block);
            }
            entry += 1;
        }
        region::free(old);
        self.overlay = Some(new);
        self.overlay_capacity = capacity;
        true
    }

    pub(super) fn overlay_entry(overlay: u32, capacity: usize, block: u64) -> (usize, bool) {
        let mut entry = (block.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 32) as usize & (capacity - 1);
        loop {
            let key = region::load(overlay, entry * 8, 8);
            if key == 0 {
                return (entry, false);
            }
            if key == block + 1 {
                return (entry, true);
            }
            entry = (entry + 1) & (capacity - 1);
        }
    }

    pub(super) fn overlay_region(capacity: usize) -> Option<u32> {
        let region_handle = region::create(capacity * (8 + BLOCK_SIZE))?;
        region::fill(region_handle, 0, capacity * 8, 0);
        Some(region_handle)
    }
}
