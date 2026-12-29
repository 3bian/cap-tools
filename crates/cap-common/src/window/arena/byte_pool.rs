// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::region;

use super::NO_REGION;

#[derive(Clone, Copy)]
pub struct BytePool {
    pub(super) handle: u32,
    pub(super) used: usize,
    pub(super) capacity: usize,
}

impl BytePool {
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

    pub fn clear(&mut self) {
        self.used = 0;
    }

    pub fn free(&mut self) {
        if self.handle != NO_REGION {
            region::free(self.handle);
            self.handle = NO_REGION;
            self.used = 0;
            self.capacity = 0;
        }
    }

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

    pub fn read(&self, offset: usize, len: usize, out: &mut [u8]) -> usize {
        if self.handle == NO_REGION || offset > self.used {
            return 0;
        }
        let avail = self.used - offset;
        let want = if len < avail { len } else { avail };
        let take = if want < out.len() { want } else { out.len() };
        region::read(self.handle, offset, &mut out[..take])
    }

    pub fn used(&self) -> usize {
        self.used
    }
}
