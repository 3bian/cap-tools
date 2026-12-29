// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod byte_pool;

use crate::system::region;
pub use crate::window::arena::byte_pool::BytePool;

pub const NO_REGION: u32 = u32::MAX;

#[derive(Clone, Copy)]
pub struct Arena {
    handle: u32,
    record_size: usize,
    count: usize,
    capacity: usize,
}

impl Arena {
    pub fn clear(&mut self) {
        self.count = 0;
    }

    pub fn free(&mut self) {
        if self.handle != NO_REGION {
            region::free(self.handle);
            self.handle = NO_REGION;
            self.count = 0;
            self.capacity = 0;
        }
    }

    pub fn get(&self, index: usize, out: &mut [u8]) -> bool {
        if index >= self.count || out.len() != self.record_size || self.handle == NO_REGION {
            return false;
        }
        let offset = index * self.record_size;
        region::read(self.handle, offset, out) == self.record_size
    }

    pub fn length(&self) -> usize {
        self.count
    }

    pub fn new(record_size: usize, initial_capacity: usize) -> Option<Arena> {
        let cap = if initial_capacity == 0 {
            1
        } else {
            initial_capacity
        };
        let width = if record_size == 0 { 1 } else { record_size };
        let bytes = cap.checked_mul(width)?;
        let handle = region::create(bytes)?;
        Some(Arena {
            handle,
            record_size: width,
            count: 0,
            capacity: cap,
        })
    }

    pub fn push(&mut self, record: &[u8]) -> Option<usize> {
        if record.len() != self.record_size || self.handle == NO_REGION {
            return None;
        }
        if self.count == self.capacity {
            let next = self.capacity.checked_mul(2)?;
            let bytes = next.checked_mul(self.record_size)?;
            if !region::grow(self.handle, bytes) {
                return None;
            }
            self.capacity = next;
        }
        let idx = self.count;
        let offset = idx.checked_mul(self.record_size)?;
        region::write(self.handle, offset, record);
        self.count += 1;
        Some(idx)
    }

    pub fn record_size(&self) -> usize {
        self.record_size
    }

    pub fn set(&self, index: usize, record: &[u8]) -> bool {
        if index >= self.count || record.len() != self.record_size || self.handle == NO_REGION {
            return false;
        }
        let offset = index * self.record_size;
        region::write(self.handle, offset, record) == self.record_size
    }
}
