// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::pool;

pub const SIZE: usize = 4096;
pub const POOL: usize = 32768;
pub const NONE: u64 = u64::MAX;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Page {
    pub slot: u32,
}

impl Page {
    pub fn new(count: usize) -> Option<Page> {
        if let Some(slot) = pool::claim(count) {
            return Some(Page { slot });
        }
        None
    }

    pub fn release(self, count: usize) {
        pool::release(self.slot, count);
    }

    pub fn clear(self) {
        pool::fill(self.slot, 0, SIZE, 0);
        self.set_length(0);
    }

    pub fn at(self, offset: u32) -> Page {
        Page {
            slot: self.slot + offset,
        }
    }

    pub fn find(self, count: u32, number: u64) -> Option<Page> {
        if let Some(slot) = pool::find(self.slot, count, number) {
            return Some(Page { slot });
        }
        None
    }

    pub fn pick_victim(self, count: u32, start: u32) -> (u32, u32) {
        pool::pick_victim(self.slot, count, start)
    }

    pub fn byte(self, at: usize) -> u8 {
        pool::byte(self.slot, at)
    }

    pub fn set_byte(self, at: usize, value: u8) {
        pool::set_byte(self.slot, at, value);
    }

    pub fn read(self, at: usize, into: &mut [u8]) -> usize {
        pool::read(self.slot, at, into)
    }

    pub fn write(self, at: usize, from: &[u8]) -> usize {
        pool::write(self.slot, at, from)
    }

    pub fn write_dirty(self, at: usize, from: &[u8]) -> usize {
        pool::write_dirty(self.slot, at, from)
    }

    pub fn fill(self, at: usize, count: usize, value: u8) {
        pool::fill(self.slot, at, count, value);
    }

    pub fn number(self) -> u64 {
        pool::number(self.slot)
    }

    pub fn set_number(self, number: u64) {
        pool::set_number(self.slot, number);
    }

    pub fn length(self) -> usize {
        pool::length(self.slot)
    }

    pub fn set_length(self, length: usize) {
        pool::set_length(self.slot, length);
    }

    pub fn dirty(self) -> bool {
        pool::dirty(self.slot)
    }

    pub fn set_dirty(self, dirty: bool) {
        pool::set_dirty(self.slot, dirty);
    }

    pub fn in_use() -> usize {
        pool::in_use()
    }

    pub fn peak() -> usize {
        pool::peak()
    }

    pub fn reset_peak() {
        pool::reset_peak();
    }
}
