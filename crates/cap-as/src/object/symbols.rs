// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::window::store::Store;

use crate::fault::Fault;

const WIDTH: usize = 48;

pub const DEFINED: u8 = 1;
pub const GLOBAL: u8 = 2;
pub const WEAK: u8 = 4;
pub const LOCAL: u8 = 8;
pub const NAMED: u8 = 16;
pub const ABSOLUTE: u8 = 32;
pub const VARIANT: u8 = 64;
pub const USED: u8 = 128;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Symbol {
    pub flags: u8,
    pub kind: u8,
    pub section: u16,
    pub pass: u32,
    pub value: u64,
    pub size: u64,
    pub sized: bool,
    pub index: u32,
    pub previous: u64,
    pub string: u32,
}

impl Symbol {
    pub const fn empty() -> Symbol {
        Symbol {
            flags: 0,
            kind: 0,
            section: 0,
            pass: 0,
            value: 0,
            size: 0,
            sized: false,
            index: 0,
            previous: 0,
            string: 0,
        }
    }

    pub fn has(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }
}

fn put(b: &mut [u8], at: usize, width: usize, v: u64) {
    let mut i = 0;
    while i < width {
        b[at + i] = (v >> (8 * i)) as u8;
        i += 1;
    }
}

fn take(b: &[u8], at: usize, width: usize) -> u64 {
    let mut v = 0u64;
    let mut i = 0;
    while i < width {
        v |= (b[at + i] as u64) << (8 * i);
        i += 1;
    }
    v
}

pub struct Symbols {
    store: Store,
}

fn window(e: cap_common::window::error::Error) -> Fault {
    Fault::bare(
        e.code().as_bytes(),
        &[b"the symbol table could not be stored"],
    )
}

impl Symbols {
    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Result<Symbols, Fault> {
        match Store::new(system, directory, WIDTH, pages) {
            Ok(store) => Ok(Symbols { store }),
            Err(e) => Err(window(e)),
        }
    }

    pub fn finish(&mut self, system: &mut System) {
        self.store.finish(system);
    }

    pub fn length(&self) -> u64 {
        self.store.length()
    }

    pub fn get(&mut self, system: &mut System, name: u32) -> Result<Symbol, Fault> {
        if name as u64 >= self.store.length() {
            return Ok(Symbol::empty());
        }
        let mut b = [0u8; WIDTH];
        if let Err(e) = self.store.get(system, name as u64, &mut b) {
            return Err(window(e));
        }
        Ok(Symbol {
            flags: b[0],
            kind: b[1],
            section: take(&b, 2, 2) as u16,
            pass: take(&b, 4, 4) as u32,
            value: take(&b, 8, 8),
            size: take(&b, 16, 8),
            sized: b[24] != 0,
            index: take(&b, 28, 4) as u32,
            previous: take(&b, 32, 8),
            string: take(&b, 40, 4) as u32,
        })
    }

    pub fn set(&mut self, system: &mut System, name: u32, s: &Symbol) -> Result<(), Fault> {
        while self.store.length() <= name as u64 {
            if let Err(e) = self.store.add(system, &[0u8; WIDTH]) {
                return Err(window(e));
            }
        }
        let mut b = [0u8; WIDTH];
        b[0] = s.flags;
        b[1] = s.kind;
        put(&mut b, 2, 2, s.section as u64);
        put(&mut b, 4, 4, s.pass as u64);
        put(&mut b, 8, 8, s.value);
        put(&mut b, 16, 8, s.size);
        b[24] = s.sized as u8;
        put(&mut b, 28, 4, s.index as u64);
        put(&mut b, 32, 8, s.previous);
        put(&mut b, 40, 4, s.string as u64);
        match self.store.set(system, name as u64, &b) {
            Ok(()) => Ok(()),
            Err(e) => Err(window(e)),
        }
    }
}
