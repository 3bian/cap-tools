// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::region;

const FIRST: usize = 4096;
const PIECE: usize = 4096;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct ByteQueue {
    region: u32,
    capacity: usize,
    head: usize,
    length: usize,
}

impl ByteQueue {
    pub const EMPTY: ByteQueue = ByteQueue {
        region: 0,
        capacity: 0,
        head: 0,
        length: 0,
    };

    pub fn len(&self) -> usize {
        self.length
    }

    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    pub fn clear(&mut self) {
        self.head = 0;
        self.length = 0;
    }

    pub fn release(&mut self) {
        if self.capacity > 0 {
            region::free(self.region);
        }
        *self = ByteQueue::EMPTY;
    }

    fn grow(&mut self, needed: usize) -> bool {
        let mut size = if self.capacity < FIRST {
            FIRST
        } else {
            self.capacity * 2
        };
        while size < needed {
            size *= 2;
        }
        let new = match region::create(size) {
            Some(new) => new,
            None => return false,
        };
        if self.capacity > 0 {
            let mut piece = [0u8; PIECE];
            let mut done = 0;
            while done < self.length {
                let count = self.peek(done, &mut piece);
                region::write(new, done, &piece[..count]);
                done += count;
            }
            region::free(self.region);
        }
        self.region = new;
        self.capacity = size;
        self.head = 0;
        true
    }

    pub fn push(&mut self, bytes: &[u8]) -> bool {
        if self.length + bytes.len() > self.capacity && !self.grow(self.length + bytes.len()) {
            return false;
        }
        let mut done = 0;
        while done < bytes.len() {
            let at = (self.head + self.length) % self.capacity;
            let mut count = bytes.len() - done;
            if count > self.capacity - at {
                count = self.capacity - at;
            }
            region::write(self.region, at, &bytes[done..done + count]);
            self.length += count;
            done += count;
        }
        true
    }

    pub fn push_byte(&mut self, byte: u8) -> bool {
        self.push(&[byte])
    }

    pub fn peek(&self, offset: usize, out: &mut [u8]) -> usize {
        if offset >= self.length {
            return 0;
        }
        let mut wanted = self.length - offset;
        if wanted > out.len() {
            wanted = out.len();
        }
        let mut done = 0;
        while done < wanted {
            let at = (self.head + offset + done) % self.capacity;
            let mut count = wanted - done;
            if count > self.capacity - at {
                count = self.capacity - at;
            }
            region::read(self.region, at, &mut out[done..done + count]);
            done += count;
        }
        wanted
    }

    pub fn skip(&mut self, count: usize) {
        let count = if count > self.length {
            self.length
        } else {
            count
        };
        if self.capacity > 0 {
            self.head = (self.head + count) % self.capacity;
        }
        self.length -= count;
        if self.length == 0 {
            self.head = 0;
        }
    }

    pub fn take(&mut self, out: &mut [u8]) -> usize {
        let count = self.peek(0, out);
        self.skip(count);
        count
    }

    pub fn pop(&mut self) -> Option<u8> {
        if self.length == 0 {
            return None;
        }
        let byte = region::byte(self.region, self.head);
        self.skip(1);
        Some(byte)
    }
}
