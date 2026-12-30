// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::region;

use crate::error::Error;

const PIECE: usize = 4096;
const TAG_GRANULE_SHIFT: u32 = 3;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Memory {
    pub base: u64,
    pub exec_dirty: bool,
    exec_pages: [u64; 64],
    pub size: u64,
    region: u32,
    tags: u32,
    tagged: bool,
    granule_shift: u32,
    made: bool,
}

impl Memory {
    pub const BLANK: Memory = Memory {
        base: 0,
        exec_dirty: false,
        exec_pages: [0; 64],
        size: 0,
        region: 0,
        tags: 0,
        tagged: false,
        granule_shift: TAG_GRANULE_SHIFT,
        made: false,
    };

    pub fn clear_exec_pages(&mut self) {
        self.exec_dirty = false;
        self.exec_pages = [0; 64];
    }

    #[inline(always)]
    pub fn contains(&self, address: u64, length: u64) -> bool {
        address >= self.base && length <= self.size && address - self.base <= self.size - length
    }

    pub fn create(base: u64, size: u64, granule: Option<u64>) -> Result<Memory, Error> {
        let region = match region::create(size as usize) {
            Some(region) => region,
            None => {
                return Err(Error::refused(b"the machine's RAM could not be made")
                    .with_help(b"give a smaller `--memory`"));
            }
        };
        let mut memory = Memory {
            base,
            exec_dirty: false,
            exec_pages: [0; 64],
            size,
            region,
            tags: 0,
            tagged: false,
            granule_shift: TAG_GRANULE_SHIFT,
            made: true,
        };
        if let Some(bytes) = granule {
            memory.granule_shift = bytes.trailing_zeros();
            let granules = size >> memory.granule_shift;
            let tag_bytes = granules.div_ceil(8) + 1;
            match region::create(tag_bytes as usize) {
                Some(tags) => {
                    memory.tags = tags;
                    memory.tagged = true;
                }
                None => {
                    region::free(region);
                    return Err(
                        Error::refused(b"the machine's tag memory could not be made")
                            .with_help(b"give a smaller `--memory`"),
                    );
                }
            }
        }
        Ok(memory)
    }

    #[inline(always)]
    pub fn mark_exec_page(&mut self, address: u64) {
        if !self.contains(address, 1) {
            return;
        }
        let slot = (((address - self.base) >> 12) as usize) & 4095;
        self.exec_pages[slot >> 6] |= 1u64 << (slot & 63);
    }

    #[inline(always)]
    pub fn read(&self, address: u64, length: u64) -> u64 {
        if !self.contains(address, length) {
            return 0;
        }
        region::load(self.region, (address - self.base) as usize, length as usize)
    }

    pub fn read_into(&self, address: u64, out: &mut [u8]) -> usize {
        if address < self.base || address - self.base >= self.size {
            return 0;
        }
        region::read(self.region, (address - self.base) as usize, out)
    }

    pub fn read_tag(&self, address: u64) -> bool {
        if !self.tagged || !self.contains(address, 1) {
            return false;
        }
        let granule = ((address - self.base) >> self.granule_shift) as usize;
        region::byte(self.tags, granule / 8) & (1 << (granule % 8)) != 0
    }

    #[inline(always)]
    pub fn read_word(&self, address: u64) -> u32 {
        self.read(address, 4) as u32
    }

    pub fn release(&mut self) {
        if self.made {
            region::free(self.region);
            if self.tagged {
                region::free(self.tags);
            }
        }
        *self = Memory::BLANK;
    }

    pub fn set_tag_granule(&mut self, bytes: u64) {
        self.granule_shift = bytes.trailing_zeros();
    }

    #[inline(always)]
    pub fn write(&mut self, address: u64, length: u64, value: u64) {
        if !self.contains(address, length) {
            return;
        }
        let offset = (address - self.base) as usize;
        region::store(self.region, offset, length as usize, value);
        if length > 0 {
            self.touch_exec(offset, length as usize);
            if self.tagged {
                self.clear_tags(offset, length as usize);
            }
        }
    }

    pub fn write_bytes(&mut self, address: u64, bytes: &[u8]) {
        if address < self.base || address - self.base >= self.size {
            return;
        }
        let offset = (address - self.base) as usize;
        let written = region::write(self.region, offset, bytes);
        if written > 0 {
            self.touch_exec(offset, written);
            if self.tagged {
                self.clear_tags(offset, written);
            }
        }
    }

    pub fn write_tag(&mut self, address: u64, tag: bool) {
        if !self.tagged || !self.contains(address, 1) {
            return;
        }
        let granule = ((address - self.base) >> self.granule_shift) as usize;
        let old = region::byte(self.tags, granule / 8);
        let bit = 1u8 << (granule % 8);
        region::set_byte(
            self.tags,
            granule / 8,
            if tag { old | bit } else { old & !bit },
        );
    }

    pub fn zero(&mut self, address: u64, count: u64) {
        if address < self.base || address - self.base >= self.size {
            return;
        }
        let offset = (address - self.base) as usize;
        let mut length = count as usize;
        if (offset as u64) + count > self.size {
            length = (self.size as usize) - offset;
        }
        region::fill(self.region, offset, length, 0);
        if length > 0 {
            self.touch_exec(offset, length);
            if self.tagged {
                self.clear_tags(offset, length);
            }
        }
    }

    fn clear_tags(&mut self, offset: usize, count: usize) {
        let first = offset >> self.granule_shift;
        let last = (offset + count - 1) >> self.granule_shift;
        let mut granule = first;
        while granule <= last {
            let old = region::byte(self.tags, granule / 8);
            region::set_byte(self.tags, granule / 8, old & !(1u8 << (granule % 8)));
            granule += 1;
        }
    }

    #[inline(always)]
    fn touch_exec(&mut self, offset: usize, count: usize) {
        if self.exec_dirty {
            return;
        }
        let first = offset >> 12;
        let last = (offset + count - 1) >> 12;
        let mut page = first;
        while page <= last {
            let slot = page & 4095;
            if self.exec_pages[slot >> 6] & (1u64 << (slot & 63)) != 0 {
                self.exec_dirty = true;
                return;
            }
            page += 1;
        }
    }
}

pub fn copy(memory: &mut Memory, from: u64, to: u64, count: u64) {
    let mut piece = [0u8; PIECE];
    let mut done = 0;
    while done < count {
        let mut length = (count - done) as usize;
        if length > PIECE {
            length = PIECE;
        }
        let got = memory.read_into(from + done, &mut piece[..length]);
        if got == 0 {
            return;
        }
        memory.write_bytes(to + done, &piece[..got]);
        done += got as u64;
    }
}
