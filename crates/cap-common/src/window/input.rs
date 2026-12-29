// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::file::File;
use crate::system::system::System;

use super::error::Error;
use super::page::{NONE, SIZE};
use super::window::Window;

const CACHE: usize = 512;

pub struct Input {
    window: Window,
    source: File,
    seekable: bool,
    position: u64,
    fetched: u64,
    end: u64,
    cache_start: u64,
    cache_len: usize,
    cache: [u8; CACHE],
}

impl Input {
    pub fn byte(&mut self, system: &mut System, offset: u64) -> Result<Option<u8>, Error> {
        if self.cache_start != NONE
            && offset >= self.cache_start
            && offset - self.cache_start < self.cache_len as u64
        {
            return Ok(Some(self.cache[(offset - self.cache_start) as usize]));
        }
        if offset >= self.end {
            return Ok(None);
        }
        let number = offset / SIZE as u64;
        let within = (offset % SIZE as u64) as usize;
        let page = match self.window.find(number) {
            Some(page) => page,
            None => {
                if !self.seekable && number >= self.fetched {
                    self.fetch(system, number)?;
                    match self.window.find(number) {
                        Some(page) => page,
                        None => return Ok(None),
                    }
                } else {
                    self.window.get(system, number)?
                }
            }
        };
        let plen = page.length();
        if within < plen {
            let avail = plen - within;
            let take = if avail < CACHE { avail } else { CACHE };
            page.read(within, &mut self.cache[..take]);
            self.cache_start = offset;
            self.cache_len = take;
            return Ok(Some(self.cache[0]));
        }
        if self.seekable {
            self.end = number * SIZE as u64 + plen as u64;
        }
        Ok(None)
    }

    pub fn finish(&mut self) {
        self.window.discard();
    }

    pub fn history(
        &mut self,
        system: &mut System,
        start: u64,
        stop: u64,
        buffer: &mut [u8],
    ) -> Result<usize, Error> {
        let mut n = 0;
        let mut offset = start;
        while offset < stop && n < buffer.len() {
            match self.byte(system, offset)? {
                Some(b) => buffer[n] = b,
                None => break,
            }
            n += 1;
            offset += 1;
        }
        Ok(n)
    }

    pub fn new(
        system: &mut System,
        source: File,
        spill: Option<File>,
        pages: u32,
    ) -> Result<Input, Error> {
        let seekable = system.seek(source, 0).is_ok();
        let backing = if seekable { Some(source) } else { spill };
        let window = Window::new(system, backing, pages)?;
        Ok(Input {
            window,
            source,
            seekable,
            position: 0,
            fetched: 0,
            end: NONE,
            cache_start: NONE,
            cache_len: 0,
            cache: [0; CACHE],
        })
    }

    pub fn next(&mut self, system: &mut System) -> Result<Option<u8>, Error> {
        let b = self.byte(system, self.position)?;
        if b.is_some() {
            self.position += 1;
        }
        Ok(b)
    }

    pub fn peek(&mut self, system: &mut System) -> Result<Option<u8>, Error> {
        self.byte(system, self.position)
    }

    pub fn position(&self) -> u64 {
        self.position
    }

    pub fn replay(&mut self, offset: u64) {
        self.position = offset;
    }

    pub fn source(&self) -> File {
        self.source
    }

    fn fetch(&mut self, system: &mut System, number: u64) -> Result<(), Error> {
        while self.fetched <= number && self.end == NONE {
            let page = self.window.evict(system)?;
            let mut bytes = [0u8; SIZE];
            let mut got = 0;
            while got < SIZE {
                match system.read(self.source, &mut bytes[got..]) {
                    Ok(0) => break,
                    Ok(n) => got += n,
                    Err(e) => return Err(Error::System(e)),
                }
            }
            page.write(0, &bytes[..got]);
            page.set_length(got);
            page.set_number(self.fetched);
            page.set_dirty(self.window.backing.is_some());
            if got < SIZE {
                self.end = self.fetched * SIZE as u64 + got as u64;
            }
            self.fetched += 1;
        }
        Ok(())
    }
}
