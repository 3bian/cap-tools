// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::system::System;
use crate::window::error::Error;
use crate::window::page::SIZE;
use crate::window::store::Store;

pub struct Bytes {
    store: Store,
    length: u64,
}

impl Bytes {
    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Result<Bytes, Error> {
        Ok(Bytes {
            store: Store::new(system, directory, SIZE, pages)?,
            length: 0,
        })
    }

    pub fn add(&mut self, system: &mut System, bytes: &[u8]) -> Result<u64, Error> {
        let start = self.length;
        let mut i = 0;
        while i < bytes.len() {
            let offset = self.length;
            let page = self.store.page(system, offset / SIZE as u64, true)?;
            let within = (offset % SIZE as u64) as usize;
            let n = page.write(within, &bytes[i..]);
            i += n;
            self.length += n as u64;
        }
        Ok(start)
    }

    pub fn get(&mut self, system: &mut System, offset: u64) -> Result<u8, Error> {
        let page = self.store.page(system, offset / SIZE as u64, false)?;
        Ok(page.byte((offset % SIZE as u64) as usize))
    }

    pub fn copy(
        &mut self,
        system: &mut System,
        offset: u64,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        let mut n = 0;
        while n < out.len() && offset + (n as u64) < self.length {
            let at = offset + n as u64;
            let page = self.store.page(system, at / SIZE as u64, false)?;
            let within = (at % SIZE as u64) as usize;
            let left = self.length - at;
            let mut stop = out.len();
            if ((stop - n) as u64) > left {
                stop = n + left as usize;
            }
            n += page.read(within, &mut out[n..stop]);
        }
        Ok(n)
    }

    pub fn set(&mut self, system: &mut System, offset: u64, byte: u8) -> Result<(), Error> {
        let page = self.store.page(system, offset / SIZE as u64, true)?;
        page.set_byte((offset % SIZE as u64) as usize, byte);
        Ok(())
    }

    pub fn length(&self) -> u64 {
        self.length
    }

    pub fn clear(&mut self) {
        self.length = 0;
    }

    pub fn finish(&mut self, system: &mut System) {
        self.store.finish(system);
    }
}
