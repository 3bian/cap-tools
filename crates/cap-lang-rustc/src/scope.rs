// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod entry;
pub mod item;

use cap_common::system::system::System;
use cap_common::text::field::Field;
use cap_common::text::names::Names;
use cap_common::window::store::Store;

use crate::problem::Problem;
use crate::scope::entry::Entry;
use crate::scope::item::Item;
use crate::tys::{Ty, Tys, UNKNOWN, window};

pub const LOCALS: usize = 4096;

const RECORD: usize = 9;

pub struct Scope {
    names: Names,
    directory: [u8; 1024],
    directory_length: usize,
    entries: Store,
    local_names: [u32; LOCALS],
    local_types: [Ty; LOCALS],
    pub local_count: usize,
}

impl Scope {
    pub fn bind(
        &mut self,
        system: &mut System,
        tys: &mut Tys,
        name: &[u8],
        ty: Ty,
    ) -> Result<(), Problem> {
        if self.local_count == LOCALS {
            return Err(Problem::Full);
        }
        let n = tys.intern(system, name)?;
        self.local_names[self.local_count] = n;
        self.local_types[self.local_count] = ty;
        self.local_count += 1;
        Ok(())
    }

    pub fn define(
        &mut self,
        system: &mut System,
        name: &[u8],
        item: Item,
        ty: Ty,
        extra: u32,
    ) -> Result<(), Problem> {
        let index = match self
            .names
            .add(system, &self.directory[..self.directory_length], name)
        {
            Ok(n) => n.index() as u64,
            Err(e) => return Err(window(e)),
        };
        let mut record = [0u8; RECORD];
        record[0] = item.number();
        Field::put32(&mut record, 1, ty);
        Field::put32(&mut record, 5, extra);
        while self.entries.length() <= index {
            if let Err(e) = self.entries.add(system, &[0u8; RECORD]) {
                return Err(window(e));
            }
        }
        match self.entries.set(system, index, &record) {
            Ok(()) => Ok(()),
            Err(e) => Err(window(e)),
        }
    }

    pub fn enter(&self) -> usize {
        self.local_count
    }

    pub fn finish(&mut self, system: &mut System) {
        self.names.finish(system);
        self.entries.finish(system);
    }

    pub fn item(&mut self, system: &mut System, name: &[u8]) -> Result<Entry, Problem> {
        let none = Entry {
            item: Item::None,
            ty: UNKNOWN,
            extra: 0,
        };
        let index = match self.names.find(system, name) {
            Ok(Some(n)) => n.index() as u64,
            Ok(None) => return Ok(none),
            Err(e) => return Err(window(e)),
        };
        if index >= self.entries.length() {
            return Ok(none);
        }
        let mut record = [0u8; RECORD];
        if let Err(e) = self.entries.get(system, index, &mut record) {
            return Err(window(e));
        }
        Ok(Entry {
            item: Item::from_number(record[0]),
            ty: Field::get32(&record, 1),
            extra: Field::get32(&record, 5),
        })
    }

    pub fn leave(&mut self, mark: usize) {
        self.local_count = mark;
    }

    pub fn lookup(
        &mut self,
        system: &mut System,
        tys: &mut Tys,
        name: &[u8],
    ) -> Result<Option<Ty>, Problem> {
        let n = tys.intern(system, name)?;
        let mut i = self.local_count;
        while i > 0 {
            i -= 1;
            if self.local_names[i] == n {
                return Ok(Some(self.local_types[i]));
            }
        }
        Ok(None)
    }

    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Result<Scope, Problem> {
        let names = match Names::new(system, directory, pages) {
            Ok(n) => n,
            Err(e) => return Err(window(e)),
        };
        let entries = match Store::new(system, directory, RECORD, pages) {
            Ok(s) => s,
            Err(e) => return Err(window(e)),
        };
        let mut d = [0u8; 1024];
        let n = if directory.len() > 1024 {
            1024
        } else {
            directory.len()
        };
        d[..n].copy_from_slice(&directory[..n]);
        Ok(Scope {
            names,
            directory: d,
            directory_length: n,
            entries,
            local_names: [0; LOCALS],
            local_types: [UNKNOWN; LOCALS],
            local_count: 0,
        })
    }

    pub fn retype(
        &mut self,
        system: &mut System,
        tys: &mut Tys,
        name: &[u8],
        ty: Ty,
    ) -> Result<(), Problem> {
        let n = tys.intern(system, name)?;
        let mut i = self.local_count;
        while i > 0 {
            i -= 1;
            if self.local_names[i] == n {
                self.local_types[i] = ty;
                return Ok(());
            }
        }
        Ok(())
    }
}
