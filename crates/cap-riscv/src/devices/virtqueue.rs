// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::devices::descriptor_chain::DescriptorChain;
use crate::devices::descriptor_chain::SEGMENTS;
use crate::machine::memory::Memory;
use crate::protocol::sizes;

const NEXT: u64 = 1;
const WRITE: u64 = 2;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Virtqueue {
    pub descriptor_area: u64,
    pub device_area: u64,
    pub driver_area: u64,
    next_available: u16,
    pub ready: bool,
    pub size: u32,
}

impl Virtqueue {
    pub const EMPTY: Virtqueue = Virtqueue {
        descriptor_area: 0,
        device_area: 0,
        driver_area: 0,
        next_available: 0,
        ready: false,
        size: 0,
    };

    pub fn put(&self, memory: &mut Memory, head: u16, length: u32) {
        if self.size == 0 || !memory.contains(self.device_area, 4 + 8 * self.size as u64) {
            return;
        }
        let used = memory.read(self.device_area + 2, 2) as u16;
        let slot = self.device_area + 4 + 8 * (used as u64 % self.size as u64);
        memory.write(slot, 4, head as u64);
        memory.write(slot + 4, 4, length as u64);
        memory.write(self.device_area + 2, 2, used.wrapping_add(1) as u64);
    }

    pub fn take(&mut self, memory: &Memory) -> Option<DescriptorChain> {
        if !self.ready
            || self.size == 0
            || !memory.contains(self.driver_area, 4 + 2 * self.size as u64)
        {
            return None;
        }
        let available = memory.read(self.driver_area + 2, 2) as u16;
        if available == self.next_available {
            return None;
        }
        let slot = self.next_available as u64 % self.size as u64;
        let head = memory.read(self.driver_area + 4 + 2 * slot, 2) as u16;
        self.next_available = self.next_available.wrapping_add(1);
        let mut chain = DescriptorChain::new(head);
        let mut readable_length = 0u64;
        let mut index = head;
        let mut step = 0;
        while step < self.size {
            step += 1;
            let entry = self.descriptor_area + 16 * index as u64;
            if index as u32 >= self.size || !memory.contains(entry, 16) {
                break;
            }
            let address = memory.read(entry, 8);
            let length = memory.read(entry + 8, 4);
            let flags = memory.read(entry + 12, 2);
            if !memory.contains(address, length)
                || readable_length + length > sizes::MESSAGE_LIMIT as u64
            {
                break;
            }
            if flags & WRITE == 0 {
                if chain.readable_count == SEGMENTS {
                    break;
                }
                chain.readable[chain.readable_count] = (address, length);
                chain.readable_count += 1;
                readable_length += length;
            } else {
                if chain.writable_count == SEGMENTS {
                    break;
                }
                chain.writable[chain.writable_count] = (address, length);
                chain.writable_count += 1;
            }
            if flags & NEXT == 0 {
                break;
            }
            index = memory.read(entry + 14, 2) as u16;
        }
        Some(chain)
    }
}
