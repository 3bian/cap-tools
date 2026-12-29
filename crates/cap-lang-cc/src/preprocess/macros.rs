// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::text::field::Field;
use cap_common::window::store::Store;

use crate::buffer::Buffer;
use crate::error::Error;

use super::definition::{Definition, HEADER};

pub struct Macros {
    offsets: Store,
    pub bodies: Buffer,
}

impl Macros {
    pub fn abandon(&mut self, start: u64) {
        self.bodies.truncate(start);
    }

    pub fn begin(&mut self, system: &mut System) -> Result<u64, Error> {
        let start = self.bodies.length();
        self.bodies.add(system, &[0u8; HEADER])?;
        Ok(start)
    }

    pub fn define(
        &mut self,
        system: &mut System,
        name: u32,
        start: u64,
        mut d: Definition,
    ) -> Result<(), Error> {
        d.end = self.bodies.length();
        let h = d.header();
        let mut i = 0;
        while i < HEADER {
            self.bodies.set(system, start + i as u64, h[i])?;
            i += 1;
        }
        self.set_slot(system, name, start + 1)
    }

    pub fn find(&mut self, system: &mut System, name: u32) -> Result<Option<Definition>, Error> {
        let slot = self.slot(system, name)?;
        if slot == 0 {
            return Ok(None);
        }
        let mut h = [0u8; HEADER];
        self.bodies.copy(system, slot - 1, &mut h)?;
        Ok(Some(Definition::from_header(&h, slot - 1 + HEADER as u64)))
    }

    pub fn finish(&mut self, system: &mut System) {
        self.offsets.finish(system);
        self.bodies.finish(system);
    }

    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Result<Macros, Error> {
        let offsets = match Store::new(system, directory, 8, pages) {
            Ok(s) => s,
            Err(e) => return Err(window(e)),
        };
        let bodies = Buffer::new(system, directory, pages)?;
        Ok(Macros { offsets, bodies })
    }

    pub fn undefine(&mut self, system: &mut System, name: u32) -> Result<(), Error> {
        if self.slot(system, name)? != 0 {
            self.set_slot(system, name, 0)?;
        }
        Ok(())
    }

    fn set_slot(&mut self, system: &mut System, name: u32, value: u64) -> Result<(), Error> {
        while self.offsets.length() <= name as u64 {
            if let Err(e) = self.offsets.add(system, &[0u8; 8]) {
                return Err(window(e));
            }
        }
        let mut b = [0u8; 8];
        Field::put64(&mut b, 0, value);
        match self.offsets.set(system, name as u64, &b) {
            Ok(()) => Ok(()),
            Err(e) => Err(window(e)),
        }
    }

    fn slot(&mut self, system: &mut System, name: u32) -> Result<u64, Error> {
        if (name as u64) >= self.offsets.length() {
            return Ok(0);
        }
        let mut b = [0u8; 8];
        if let Err(e) = self.offsets.get(system, name as u64, &mut b) {
            return Err(window(e));
        }
        Ok(Field::get64(&b, 0))
    }
}

fn window(e: cap_common::window::error::Error) -> Error {
    Error::window(e)
}
