// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::region;

pub const NO_REGION: u32 = u32::MAX;

#[derive(Clone, Copy)]
pub struct Arena {
    handle: u32,
    record_size: usize,
    count: usize,
    capacity: usize,
}

impl Arena {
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

    pub fn free(&mut self) {
        if self.handle != NO_REGION {
            region::free(self.handle);
            self.handle = NO_REGION;
            self.count = 0;
            self.capacity = 0;
        }
    }

    pub fn length(&self) -> usize {
        self.count
    }

    pub fn record_size(&self) -> usize {
        self.record_size
    }

    pub fn clear(&mut self) {
        self.count = 0;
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

    pub fn get(&self, index: usize, out: &mut [u8]) -> bool {
        if index >= self.count || out.len() != self.record_size || self.handle == NO_REGION {
            return false;
        }
        let offset = index * self.record_size;
        region::read(self.handle, offset, out) == self.record_size
    }

    pub fn set(&self, index: usize, record: &[u8]) -> bool {
        if index >= self.count || record.len() != self.record_size || self.handle == NO_REGION {
            return false;
        }
        let offset = index * self.record_size;
        region::write(self.handle, offset, record) == self.record_size
    }
}

#[derive(Clone, Copy)]
pub struct BytePool {
    handle: u32,
    used: usize,
    capacity: usize,
}

impl BytePool {
    pub fn new(initial_bytes: usize) -> Option<BytePool> {
        let cap = if initial_bytes < 4096 {
            4096
        } else {
            initial_bytes
        };
        let handle = region::create(cap)?;
        Some(BytePool {
            handle,
            used: 0,
            capacity: cap,
        })
    }

    pub fn free(&mut self) {
        if self.handle != NO_REGION {
            region::free(self.handle);
            self.handle = NO_REGION;
            self.used = 0;
            self.capacity = 0;
        }
    }

    pub fn used(&self) -> usize {
        self.used
    }

    pub fn clear(&mut self) {
        self.used = 0;
    }

    pub fn append(&mut self, bytes: &[u8]) -> Option<usize> {
        if self.handle == NO_REGION {
            return None;
        }
        let end = self.used.checked_add(bytes.len())?;
        if end > self.capacity {
            let mut next = self.capacity;
            while next < end {
                next = next.checked_mul(2)?;
            }
            if !region::grow(self.handle, next) {
                return None;
            }
            self.capacity = next;
        }
        let start = self.used;
        region::write(self.handle, start, bytes);
        self.used = end;
        Some(start)
    }

    pub fn read(&self, offset: usize, len: usize, out: &mut [u8]) -> usize {
        if self.handle == NO_REGION || offset > self.used {
            return 0;
        }
        let avail = self.used - offset;
        let want = if len < avail { len } else { avail };
        let take = if want < out.len() { want } else { out.len() };
        region::read(self.handle, offset, &mut out[..take])
    }
}
