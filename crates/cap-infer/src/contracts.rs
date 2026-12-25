// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common::window::store::Store;

use crate::contract::{Contract, WIDTH};
use crate::error::{Error, lisp, window};
use crate::source::head;
use crate::text::{Name, Text};
use crate::types::Types;

const BUCKETS: usize = 1024;
const NO_LINK: u32 = u32::MAX;
const ENTRY_WIDTH: usize = WIDTH + 4;

fn hash_bytes(bytes: &[u8]) -> usize {
    let mut h: u32 = 2166136261;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u32;
        h = h.wrapping_mul(16777619);
        i += 1;
    }
    (h as usize) & (BUCKETS - 1)
}

pub struct Contracts {
    store: Store,
    heads: [u32; BUCKETS],
}

impl Contracts {
    pub fn new(system: &mut System, directory: &[u8]) -> Result<Contracts, Error> {
        match Store::new(system, directory, ENTRY_WIDTH, 32) {
            Ok(store) => Ok(Contracts {
                store,
                heads: [NO_LINK; BUCKETS],
            }),
            Err(e) => Err(window(e)),
        }
    }

    pub fn finish(&mut self, system: &mut System) {
        self.store.finish(system);
    }

    pub fn length(&self) -> u64 {
        self.store.length()
    }

    pub fn get(&mut self, system: &mut System, index: u64) -> Result<Contract, Error> {
        let mut b = [0u8; ENTRY_WIDTH];
        if let Err(e) = self.store.get(system, index, &mut b) {
            return Err(window(e));
        }
        let mut raw = [0u8; WIDTH];
        raw.copy_from_slice(&b[..WIDTH]);
        Ok(Contract::decode(&raw))
    }

    pub fn set(&mut self, system: &mut System, index: u64, c: &Contract) -> Result<(), Error> {
        let mut b = [0u8; ENTRY_WIDTH];
        if let Err(e) = self.store.get(system, index, &mut b) {
            return Err(window(e));
        }
        let mut raw = [0u8; WIDTH];
        c.encode(&mut raw);
        b[..WIDTH].copy_from_slice(&raw);
        match self.store.set(system, index, &b) {
            Ok(()) => Ok(()),
            Err(e) => Err(window(e)),
        }
    }

    pub fn add(&mut self, system: &mut System, c: &Contract) -> Result<u64, Error> {
        if let Some((i, old)) = self.find_exact(system, &c.name)? {
            let mut merged = *c;
            if !c.has_contract && old.has_contract {
                merged = old;
                merged.defined = old.defined || c.defined;
            }
            merged.noreturn = old.noreturn || c.noreturn;
            if merged.map.kind == crate::place::NOWHERE {
                merged.map = old.map;
            }
            if c.map.kind != crate::place::NOWHERE {
                merged.map = c.map;
            }
            self.set(system, i, &merged)?;
            return Ok(i);
        }
        let bucket = hash_bytes(c.name.get());
        let prev = self.heads[bucket];
        let mut raw = [0u8; WIDTH];
        c.encode(&mut raw);
        let mut b = [0u8; ENTRY_WIDTH];
        b[..WIDTH].copy_from_slice(&raw);
        cap_common::text::field::Field::put32(&mut b, WIDTH, prev);
        match self.store.add(system, &b) {
            Ok(i) => {
                self.heads[bucket] = i as u32;
                Ok(i)
            }
            Err(e) => Err(window(e)),
        }
    }

    fn find_exact(
        &mut self,
        system: &mut System,
        name: &Name,
    ) -> Result<Option<(u64, Contract)>, Error> {
        let mut cur = self.heads[hash_bytes(name.get())];
        let mut b = [0u8; ENTRY_WIDTH];
        while cur != NO_LINK {
            let idx = cur as u64;
            if let Err(e) = self.store.get(system, idx, &mut b) {
                return Err(window(e));
            }
            if crate::codec::take_name(&b, 0) == *name {
                let mut raw = [0u8; WIDTH];
                raw.copy_from_slice(&b[..WIDTH]);
                return Ok(Some((idx, Contract::decode(&raw))));
            }
            cur = cap_common::text::field::Field::get32(&b, WIDTH);
        }
        Ok(None)
    }

    pub fn find(
        &mut self,
        system: &mut System,
        name: &Name,
    ) -> Result<Option<(u64, Contract)>, Error> {
        if let Some(found) = self.find_exact(system, name)? {
            return Ok(Some(found));
        }
        let n = name.get();
        if n.len() > 2 && &n[..2] == b"c/" {
            let bare = Name::from(&n[2..]);
            if let Some(bare) = bare {
                return self.find_exact(system, &bare);
            }
        }
        Ok(None)
    }

    pub fn read(
        &mut self,
        system: &mut System,
        path: &[u8],
        types: &mut Types,
        directory: &[u8],
    ) -> Result<u64, Error> {
        let file = match system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => return Err(Error::Open),
        };
        let input = match Input::new(system, file, None, 2) {
            Ok(i) => i,
            Err(e) => {
                system.close(file);
                return Err(window(e));
            }
        };
        let mut reader = Reader::new(input, 0, Limits::new());
        let mut nodes = match Nodes::new(system, directory, 2) {
            Ok(n) => n,
            Err(e) => {
                reader.input.finish();
                system.close(file);
                return Err(lisp(e));
            }
        };
        let result = self.forms(system, &mut reader, &mut nodes, types);
        nodes.finish(system);
        reader.input.finish();
        system.close(file);
        result
    }

    fn forms(
        &mut self,
        system: &mut System,
        reader: &mut Reader,
        nodes: &mut Nodes,
        types: &mut Types,
    ) -> Result<u64, Error> {
        let mut count = 0;
        loop {
            match reader.run(system, nodes) {
                Ok(true) => {}
                Ok(false) => return Ok(count),
                Err(e) => return Err(lisp(e)),
            }
            let h = match head(system, nodes, 0)? {
                Some(h) => h,
                None => continue,
            };
            if !h.is(b"extern") && !h.is(b"declare") {
                continue;
            }
            if let Some(mut c) = Contract::parse(system, nodes, types, 0)? {
                c.map = crate::place::Insert::nowhere();
                self.add(system, &c)?;
                count += 1;
            }
        }
    }

    pub fn write(&mut self, system: &mut System, file: File) -> Result<u64, Error> {
        let mut i = 0;
        let mut count = 0;
        while i < self.store.length() {
            let c = self.get(system, i)?;
            if c.defined && c.emittable() {
                let mut t = Text::new();
                c.write(&mut t);
                if system.write(file, t.get()).is_err() {
                    return Err(Error::Open);
                }
                count += 1;
            }
            i += 1;
        }
        Ok(count)
    }
}
