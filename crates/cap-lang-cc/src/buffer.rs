// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::window::page::SIZE;
use cap_common::window::store::Store;

use crate::error::Error;

pub struct Buffer {
    store: Store,
    length: u64,
}

impl Buffer {
    pub fn add(&mut self, system: &mut System, bytes: &[u8]) -> Result<(), Error> {
        let mut i = 0;
        while i < bytes.len() {
            let page = match self.store.page(system, self.length / SIZE as u64, true) {
                Ok(p) => p,
                Err(e) => return Err(window(e)),
            };
            let n = page.write((self.length % SIZE as u64) as usize, &bytes[i..]);
            i += n;
            self.length += n as u64;
        }
        Ok(())
    }

    pub fn copy(&mut self, system: &mut System, at: u64, out: &mut [u8]) -> Result<usize, Error> {
        let mut n = 0;
        while n < out.len() && at + (n as u64) < self.length {
            let here = at + n as u64;
            let page = match self.store.page(system, here / SIZE as u64, false) {
                Ok(p) => p,
                Err(e) => return Err(window(e)),
            };
            let mut stop = out.len();
            if (stop - n) as u64 > self.length - here {
                stop = n + (self.length - here) as usize;
            }
            n += page.read((here % SIZE as u64) as usize, &mut out[n..stop]);
        }
        Ok(n)
    }

    pub fn duplicate(&mut self, system: &mut System, from: u64, to: u64) -> Result<(), Error> {
        let mut chunk = [0u8; 512];
        let mut at = from;
        while at < to {
            let mut n = (to - at) as usize;
            if n > chunk.len() {
                n = chunk.len();
            }
            let got = self.copy(system, at, &mut chunk[..n])?;
            self.add(system, &chunk[..got])?;
            at += got as u64;
        }
        Ok(())
    }

    pub fn finish(&mut self, system: &mut System) {
        self.store.finish(system);
    }

    pub fn get(&mut self, system: &mut System, at: u64) -> Result<u8, Error> {
        match self.store.page(system, at / SIZE as u64, false) {
            Ok(p) => Ok(p.byte((at % SIZE as u64) as usize)),
            Err(e) => Err(window(e)),
        }
    }

    pub fn insert(&mut self, system: &mut System, at: u64, bytes: &[u8]) -> Result<(), Error> {
        let end = self.length;
        self.add(system, bytes)?;
        self.rotate(system, at, end, self.length)
    }

    pub fn length(&self) -> u64 {
        self.length
    }

    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Result<Buffer, Error> {
        match Store::new(system, directory, SIZE, pages) {
            Ok(store) => Ok(Buffer { store, length: 0 }),
            Err(e) => Err(window(e)),
        }
    }

    pub fn remove(&mut self, system: &mut System, from: u64, to: u64) -> Result<(), Error> {
        let end = self.length;
        self.rotate(system, from, to, end)?;
        self.truncate(end - (to - from));
        Ok(())
    }

    pub fn rotate(
        &mut self,
        system: &mut System,
        from: u64,
        middle: u64,
        to: u64,
    ) -> Result<(), Error> {
        if from >= middle || middle >= to {
            return Ok(());
        }
        self.reverse(system, from, middle)?;
        self.reverse(system, middle, to)?;
        self.reverse(system, from, to)
    }

    pub fn set(&mut self, system: &mut System, at: u64, b: u8) -> Result<(), Error> {
        match self.store.page(system, at / SIZE as u64, true) {
            Ok(p) => {
                p.set_byte((at % SIZE as u64) as usize, b);
                Ok(())
            }
            Err(e) => Err(window(e)),
        }
    }

    pub fn truncate(&mut self, length: u64) {
        if length < self.length {
            self.length = length;
        }
    }

    fn reverse(&mut self, system: &mut System, from: u64, to: u64) -> Result<(), Error> {
        let mut a = from;
        let mut b = to;
        while a + 1 < b {
            b -= 1;
            let x = self.get(system, a)?;
            let y = self.get(system, b)?;
            self.set(system, a, y)?;
            self.set(system, b, x)?;
            a += 1;
        }
        Ok(())
    }
}

fn window(e: cap_common::window::error::Error) -> Error {
    Error::window(e)
}
