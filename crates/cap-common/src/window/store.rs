// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::access::Access;
use crate::system::file::File;
use crate::system::system::System;

use super::error::Error;
use super::page::{Page, SIZE};
use super::window::Window;

pub struct Store {
    window: Window,
    file: File,
    width: usize,
    per_page: u64,
    length: u64,
    made: u64,
}

impl Store {
    pub fn add(&mut self, system: &mut System, record: &[u8]) -> Result<u64, Error> {
        let index = self.length;
        self.length += 1;
        self.set(system, index, record)?;
        Ok(index)
    }

    pub fn finish(&mut self, system: &mut System) {
        self.window.discard();
        system.close(self.file);
    }

    pub fn get(&mut self, system: &mut System, index: u64, out: &mut [u8]) -> Result<(), Error> {
        let page = self.page(system, index / self.per_page, false)?;
        let start = (index % self.per_page) as usize * self.width;
        let n = if self.width < out.len() {
            self.width
        } else {
            out.len()
        };
        page.read(start, &mut out[..n]);
        Ok(())
    }

    pub fn length(&self) -> u64 {
        self.length
    }

    pub fn new(
        system: &mut System,
        directory: &[u8],
        width: usize,
        pages: u32,
    ) -> Result<Store, Error> {
        let width = if width == 0 { 1 } else { width };
        let file = match system.open(directory, Access::Temporary) {
            Ok(file) => file,
            Err(e) => return Err(Error::System(e)),
        };
        let window = match Window::new(system, Some(file), pages) {
            Ok(window) => window,
            Err(e) => {
                system.close(file);
                return Err(e);
            }
        };
        Ok(Store {
            window,
            file,
            width,
            per_page: (SIZE / width) as u64,
            length: 0,
            made: 0,
        })
    }

    pub fn page(&mut self, system: &mut System, number: u64, writing: bool) -> Result<Page, Error> {
        if number > self.made {
            return Err(Error::Beyond);
        }
        let page = if number < self.made {
            self.window.get(system, number)?
        } else {
            let page = self.window.evict(system)?;
            page.clear();
            page.set_length(SIZE);
            page.set_number(number);
            page.set_dirty(true);
            self.window.remember(number, page);
            self.made = number + 1;
            page
        };
        if writing {
            page.set_dirty(true);
        }
        Ok(page)
    }

    pub fn set(&mut self, system: &mut System, index: u64, record: &[u8]) -> Result<(), Error> {
        let page = self.page(system, index / self.per_page, false)?;
        let start = (index % self.per_page) as usize * self.width;
        let n = if self.width < record.len() {
            self.width
        } else {
            record.len()
        };
        page.write_dirty(start, &record[..n]);
        if n < self.width {
            page.fill(start + n, self.width - n, 0);
        }
        Ok(())
    }

    pub fn truncate(&mut self, length: u64) {
        if length < self.length {
            self.length = length;
        }
    }

    pub fn width(&self) -> usize {
        self.width
    }
}
