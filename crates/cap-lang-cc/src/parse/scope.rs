// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::buffer::Buffer;
use crate::error::Error;
use cap_common::system::system::System;
use cap_common::text::field::Field;
use cap_common::window::store::Store;

pub const DEPTH: usize = 512;

const NONE: u8 = 0;
const TYPEDEF: u8 = 1;
const ORDINARY: u8 = 2;

pub struct Scope {
    meanings: Store,
    undo: Buffer,
    marks: [u64; DEPTH],
    pub depth: usize,
    pub track_top: bool,
}

impl Scope {
    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Result<Scope, Error> {
        let meanings = match Store::new(system, directory, 1, pages) {
            Ok(s) => s,
            Err(e) => return Err(Error::window(e)),
        };
        let undo = Buffer::new(system, directory, pages)?;
        Ok(Scope {
            meanings,
            undo,
            marks: [0; DEPTH],
            depth: 0,
            track_top: false,
        })
    }

    pub fn mark(&self) -> u64 {
        self.undo.length()
    }

    pub fn save_marks(&self) -> ([u64; 32], usize, u64) {
        let mut saved = [0u64; 32];
        let n = if self.depth < 32 { self.depth } else { 32 };
        let mut i = 0usize;
        while i < n {
            saved[i] = self.marks[i];
            i += 1;
        }
        (saved, self.depth, self.undo.length())
    }

    pub fn restore_marks(
        &mut self,
        system: &mut System,
        saved: &[u64; 32],
        depth: usize,
        mark: u64,
    ) -> Result<(), Error> {
        self.rewind(system, mark)?;
        let n = if depth < 32 { depth } else { 32 };
        let mut i = 0usize;
        while i < n {
            self.marks[i] = saved[i];
            i += 1;
        }
        self.depth = depth;
        Ok(())
    }

    pub fn rewind(&mut self, system: &mut System, mark: u64) -> Result<(), Error> {
        while self.undo.length() > mark {
            let at = self.undo.length() - 5;
            let mut entry = [0u8; 5];
            self.undo.copy(system, at, &mut entry)?;
            let name = Field::get32(&entry, 0);
            self.set(system, name, entry[4])?;
            self.undo.truncate(at);
        }
        Ok(())
    }

    fn get(&mut self, system: &mut System, name: u32) -> Result<u8, Error> {
        if name as u64 >= self.meanings.length() {
            return Ok(NONE);
        }
        let mut b = [0u8; 1];
        match self.meanings.get(system, name as u64, &mut b) {
            Ok(()) => Ok(b[0]),
            Err(e) => Err(Error::window(e)),
        }
    }

    fn set(&mut self, system: &mut System, name: u32, meaning: u8) -> Result<(), Error> {
        while self.meanings.length() <= name as u64 {
            if let Err(e) = self.meanings.add(system, &[NONE]) {
                return Err(Error::window(e));
            }
        }
        match self.meanings.set(system, name as u64, &[meaning]) {
            Ok(()) => Ok(()),
            Err(e) => Err(Error::window(e)),
        }
    }

    pub fn lookup(&mut self, system: &mut System, name: u32) -> Result<bool, Error> {
        Ok(self.get(system, name)? == TYPEDEF)
    }

    pub fn bind(&mut self, system: &mut System, name: u32, typedef: bool) -> Result<(), Error> {
        let old = self.get(system, name)?;
        let new = if typedef { TYPEDEF } else { ORDINARY };
        if old == new || (!typedef && old == NONE) {
            return Ok(());
        }
        if self.depth > 0 || self.track_top {
            let mut entry = [0u8; 5];
            Field::put32(&mut entry, 0, name);
            entry[4] = old;
            self.undo.add(system, &entry)?;
        }
        self.set(system, name, new)
    }

    pub fn enter(&mut self, at: &crate::lex::token::Token) -> Result<(), Error> {
        if self.depth == DEPTH {
            return Err(Error::at(b"R010", at, &[b"blocks nested too deeply"]));
        }
        self.marks[self.depth] = self.undo.length();
        self.depth += 1;
        Ok(())
    }

    pub fn leave(&mut self, system: &mut System) -> Result<(), Error> {
        if self.depth == 0 {
            return Ok(());
        }
        self.depth -= 1;
        let mark = self.marks[self.depth];
        while self.undo.length() > mark {
            let at = self.undo.length() - 5;
            let mut entry = [0u8; 5];
            self.undo.copy(system, at, &mut entry)?;
            let name = Field::get32(&entry, 0);
            self.set(system, name, entry[4])?;
            self.undo.truncate(at);
        }
        Ok(())
    }

    pub fn finish(&mut self, system: &mut System) {
        self.meanings.finish(system);
        self.undo.finish(system);
    }
}
