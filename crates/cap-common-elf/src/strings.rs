// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::text::bytes::Bytes;

use crate::error::Error;

pub struct Strings {
    bytes: Bytes,
}

impl Strings {
    pub fn add(&mut self, system: &mut System, name: &[u8]) -> Result<u32, Error> {
        let mut i = 0;
        while i < name.len() {
            if name[i] == 0 {
                return Err(Error::Format);
            }
            i += 1;
        }
        if self.bytes.length() + name.len() as u64 + 1 > u32::MAX as u64 {
            return Err(Error::Limit);
        }
        let offset = match self.bytes.add(system, name) {
            Ok(offset) => offset,
            Err(e) => return Err(Error::Window(e)),
        };
        if let Err(e) = self.bytes.add(system, &[0]) {
            return Err(Error::Window(e));
        }
        Ok(offset as u32)
    }

    pub fn copy(
        &mut self,
        system: &mut System,
        offset: u64,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        match self.bytes.copy(system, offset, out) {
            Ok(n) => Ok(n),
            Err(e) => Err(Error::Window(e)),
        }
    }

    pub fn finish(&mut self, system: &mut System) {
        self.bytes.finish(system);
    }

    pub fn get(
        &mut self,
        system: &mut System,
        offset: u32,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        let mut at = offset as u64;
        let mut n = 0;
        loop {
            if at >= self.bytes.length() {
                return Err(Error::Format);
            }
            let b = match self.bytes.get(system, at) {
                Ok(b) => b,
                Err(e) => return Err(Error::Window(e)),
            };
            if b == 0 {
                return Ok(n);
            }
            if n == out.len() {
                return Err(Error::Limit);
            }
            out[n] = b;
            n += 1;
            at += 1;
        }
    }

    pub fn length(&self) -> u64 {
        self.bytes.length()
    }

    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Result<Strings, Error> {
        let mut bytes = match Bytes::new(system, directory, pages) {
            Ok(bytes) => bytes,
            Err(e) => return Err(Error::Window(e)),
        };
        if let Err(e) = bytes.add(system, &[0]) {
            bytes.finish(system);
            return Err(Error::Window(e));
        }
        Ok(Strings { bytes })
    }
}
