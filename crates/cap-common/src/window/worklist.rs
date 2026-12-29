// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::system::System;
use crate::text::field::Field;

use super::error::Error;
use super::page::SIZE;
use super::store::Store;

const BITS_PER_PAGE: u64 = (SIZE as u64) * 8;

pub struct Worklist {
    queue: Store,
    visited: Store,
    head: u64,
    tail: u64,
    visited_pages: u64,
    visited_count: u64,
}

impl Worklist {
    pub fn clear(&mut self, system: &mut System) -> Result<(), Error> {
        self.head = 0;
        self.tail = 0;
        self.queue.truncate(0);
        let mut p = 0;
        while p < self.visited_pages {
            let page = self.visited.page(system, p, true)?;
            page.clear();
            page.set_length(SIZE);
            page.set_dirty(true);
            p += 1;
        }
        self.visited_count = 0;
        Ok(())
    }

    pub fn finish(&mut self, system: &mut System) {
        self.queue.finish(system);
        self.visited.finish(system);
        self.head = 0;
        self.tail = 0;
        self.visited_pages = 0;
        self.visited_count = 0;
    }

    pub fn is_empty(&self) -> bool {
        self.head == self.tail
    }

    pub fn is_visited(&mut self, system: &mut System, id: u32) -> Result<bool, Error> {
        let page_num = (id as u64) / BITS_PER_PAGE;
        if page_num >= self.visited_pages {
            return Ok(false);
        }
        let page = self.visited.page(system, page_num, false)?;
        let bit_in_page = ((id as u64) % BITS_PER_PAGE) as usize;
        let byte = page.byte(bit_in_page >> 3);
        Ok((byte & (1u8 << (bit_in_page & 7))) != 0)
    }

    pub fn len(&self) -> u64 {
        self.tail - self.head
    }

    pub fn mark_visited(&mut self, system: &mut System, id: u32) -> Result<bool, Error> {
        let page_num = (id as u64) / BITS_PER_PAGE;
        while self.visited_pages <= page_num {
            self.visited.page(system, self.visited_pages, true)?;
            self.visited_pages += 1;
        }
        let page = self.visited.page(system, page_num, false)?;
        let bit_in_page = ((id as u64) % BITS_PER_PAGE) as usize;
        let byte_idx = bit_in_page >> 3;
        let mask = 1u8 << (bit_in_page & 7);
        let old = page.byte(byte_idx);
        if (old & mask) != 0 {
            return Ok(false);
        }
        page.set_byte(byte_idx, old | mask);
        page.set_dirty(true);
        self.visited_count += 1;
        Ok(true)
    }

    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Result<Worklist, Error> {
        let mut queue = Store::new(system, directory, 4, pages)?;
        let visited = match Store::new(system, directory, SIZE, pages) {
            Ok(store) => store,
            Err(e) => {
                queue.finish(system);
                return Err(e);
            }
        };
        Ok(Worklist {
            queue,
            visited,
            head: 0,
            tail: 0,
            visited_pages: 0,
            visited_count: 0,
        })
    }

    pub fn pop(&mut self, system: &mut System) -> Result<Option<u32>, Error> {
        if self.head >= self.tail {
            return Ok(None);
        }
        let mut rec = [0u8; 4];
        self.queue.get(system, self.head, &mut rec)?;
        let id = Field::get32(&rec, 0);
        self.head += 1;
        if self.head == self.tail {
            self.head = 0;
            self.tail = 0;
            self.queue.truncate(0);
        }
        Ok(Some(id))
    }

    pub fn push_if_new(&mut self, system: &mut System, id: u32) -> Result<bool, Error> {
        if !self.mark_visited(system, id)? {
            return Ok(false);
        }
        let mut rec = [0u8; 4];
        Field::put32(&mut rec, 0, id);
        self.queue.add(system, &rec)?;
        self.tail += 1;
        Ok(true)
    }

    pub fn visited_count(&self) -> u64 {
        self.visited_count
    }
}
