// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::machine::memory::Memory;

pub const SEGMENTS: usize = 64;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct DescriptorChain {
    pub head: u16,
    pub readable: [(u64, u64); SEGMENTS],
    pub readable_count: usize,
    pub writable: [(u64, u64); SEGMENTS],
    pub writable_count: usize,
}

impl DescriptorChain {
    pub fn new(head: u16) -> DescriptorChain {
        DescriptorChain {
            head,
            readable: [(0, 0); SEGMENTS],
            readable_count: 0,
            writable: [(0, 0); SEGMENTS],
            writable_count: 0,
        }
    }

    pub fn fill(&self, memory: &mut Memory, bytes: &[u8]) -> u32 {
        self.fill_at(memory, 0, bytes) as u32
    }

    pub fn fill_at(&self, memory: &mut Memory, offset: u64, bytes: &[u8]) -> usize {
        let mut skipped = 0u64;
        let mut written = 0;
        let mut index = 0;
        while index < self.writable_count && written < bytes.len() {
            let (address, length) = self.writable[index];
            index += 1;
            if skipped + length <= offset {
                skipped += length;
                continue;
            }
            let inside = offset.saturating_sub(skipped);
            skipped += length;
            let mut count = (length - inside) as usize;
            if count > bytes.len() - written {
                count = bytes.len() - written;
            }
            memory.write_bytes(address + inside, &bytes[written..written + count]);
            written += count;
        }
        written
    }

    pub fn writable_length(&self) -> u64 {
        let mut total = 0;
        let mut index = 0;
        while index < self.writable_count {
            total += self.writable[index].1;
            index += 1;
        }
        total
    }

    pub fn readable_length(&self) -> u64 {
        let mut total = 0;
        let mut index = 0;
        while index < self.readable_count {
            total += self.readable[index].1;
            index += 1;
        }
        total
    }

    pub fn read(&self, memory: &Memory, offset: u64, out: &mut [u8]) -> usize {
        let mut skipped = 0u64;
        let mut done = 0;
        let mut index = 0;
        while index < self.readable_count && done < out.len() {
            let (address, length) = self.readable[index];
            index += 1;
            if skipped + length <= offset {
                skipped += length;
                continue;
            }
            let inside = offset.saturating_sub(skipped);
            skipped += length;
            let mut count = (length - inside) as usize;
            if count > out.len() - done {
                count = out.len() - done;
            }
            let got = memory.read_into(address + inside, &mut out[done..done + count]);
            done += got;
            if got < count {
                break;
            }
        }
        done
    }
}
