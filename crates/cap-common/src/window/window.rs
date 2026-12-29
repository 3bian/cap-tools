// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::file::File;
use crate::system::system::System;

use super::error::Error;
use super::page::{NONE, Page, SIZE};

pub const DEFAULT_PAGES: u32 = 16;
pub const MAX_PAGES: u32 = 1024;

pub struct Window {
    pub backing: Option<File>,
    pub seekable: bool,
    first: Page,
    count: u32,
    victim: u32,
    last_number: u64,
    last_slot: u32,
}

impl Window {
    pub fn discard(&mut self) {
        self.last_number = NONE;
        if self.count > 0 {
            let mut i = 0;
            while i < self.count {
                self.first.at(i).set_number(NONE);
                i += 1;
            }
            self.first.release(self.count as usize);
            self.count = 0;
        }
    }

    pub fn evict(&mut self, system: &mut System) -> Result<Page, Error> {
        let (chosen, next) = self.first.pick_victim(self.count, self.victim);
        self.victim = next;
        let page = self.first.at(chosen);
        if page.slot == self.last_slot {
            self.last_number = NONE;
        }
        if page.number() != NONE && page.dirty() {
            self.write_out(system, page)?;
        }
        page.set_number(NONE);
        page.set_dirty(false);
        page.set_length(0);
        Ok(page)
    }

    pub fn find(&self, number: u64) -> Option<Page> {
        self.first.find(self.count, number)
    }

    pub fn finish(&mut self, system: &mut System) -> Result<(), Error> {
        let mut result = Ok(());
        loop {
            let mut lowest: Option<Page> = None;
            let mut i = 0;
            while i < self.count {
                let page = self.first.at(i);
                if page.number() != NONE && page.dirty() {
                    let lower = match lowest {
                        Some(l) => page.number() < l.number(),
                        None => true,
                    };
                    if lower {
                        lowest = Some(page);
                    }
                }
                i += 1;
            }
            match lowest {
                Some(page) => {
                    if let Err(e) = self.write_out(system, page) {
                        page.set_dirty(false);
                        result = Err(e);
                    }
                }
                None => break,
            }
        }
        self.discard();
        result
    }

    pub fn get(&mut self, system: &mut System, number: u64) -> Result<Page, Error> {
        if number == self.last_number {
            return Ok(Page {
                slot: self.last_slot,
            });
        }
        if let Some(page) = self.find(number) {
            self.last_number = number;
            self.last_slot = page.slot;
            return Ok(page);
        }
        let file = match self.backing {
            Some(file) if self.seekable => file,
            _ => return Err(Error::Evicted),
        };
        let page = self.evict(system)?;
        if let Err(e) = system.seek(file, number * SIZE as u64) {
            return Err(Error::System(e));
        }
        let mut bytes = [0u8; SIZE];
        let mut got = 0;
        while got < SIZE {
            match system.read(file, &mut bytes[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) => return Err(Error::System(e)),
            }
        }
        page.write(0, &bytes[..got]);
        page.set_length(got);
        page.set_number(number);
        self.last_number = number;
        self.last_slot = page.slot;
        Ok(page)
    }

    pub fn new(system: &mut System, backing: Option<File>, pages: u32) -> Result<Window, Error> {
        if !Window::valid(pages) {
            return Err(Error::Ring);
        }
        let first = match Page::new(pages as usize) {
            Some(page) => page,
            None => return Err(Error::Pool),
        };
        let seekable = match backing {
            Some(file) => system.seek(file, 0).is_ok(),
            None => false,
        };
        Ok(Window {
            backing,
            seekable,
            first,
            count: pages,
            victim: 0,
            last_number: NONE,
            last_slot: 0,
        })
    }

    pub fn pages(&self) -> u32 {
        self.count
    }

    pub fn remember(&mut self, number: u64, page: Page) {
        self.last_number = number;
        self.last_slot = page.slot;
    }

    pub fn valid(pages: u32) -> bool {
        pages >= 2 && pages <= MAX_PAGES && pages & (pages - 1) == 0
    }

    fn write_out(&mut self, system: &mut System, page: Page) -> Result<(), Error> {
        let file = match self.backing {
            Some(file) => file,
            None => return Err(Error::Evicted),
        };
        if self.seekable
            && let Err(e) = system.seek(file, page.number() * SIZE as u64)
        {
            return Err(Error::System(e));
        }
        let length = page.length();
        let mut bytes = [0u8; SIZE];
        page.read(0, &mut bytes[..length]);
        if let Err(e) = system.write(file, &bytes[..length]) {
            return Err(Error::System(e));
        }
        page.set_dirty(false);
        Ok(())
    }
}
