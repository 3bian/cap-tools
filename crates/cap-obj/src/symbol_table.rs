// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::text::field::Field;
use cap_common::window::input::Input;
use cap_common::window::store::Store;
use cap_common_elf::binding::Binding;
use cap_common_elf::error::Error;
use cap_common_elf::symbol::Symbol;

use crate::elf_symbols::ElfSymbols;
use crate::symbol_filter::SymbolFilter;
use crate::symbol_record::{PREFIX, SIZE, SymbolRecord};

const NAME: usize = 4096;

pub struct SymbolTable {
    first: [u8; NAME],
    second: [u8; NAME],
}

impl SymbolTable {
    pub fn new() -> SymbolTable {
        SymbolTable {
            first: [0; NAME],
            second: [0; NAME],
        }
    }

    pub fn read_entry(
        &mut self,
        system: &mut System,
        input: &mut Input,
        elf: &ElfSymbols,
        store: &mut Store,
        index: u64,
        name_out: &mut [u8],
    ) -> Result<(SymbolRecord, usize), Error> {
        let mut raw = [0u8; SIZE];
        store.get(system, index, &mut raw).map_err(Error::Window)?;
        let rec = SymbolRecord::decode(&raw);
        let n = match elf.name(system, input, rec.name_offset, name_out) {
            Ok(n) => n,
            Err(Error::Limit) => name_out.len(),
            Err(e) => return Err(e),
        };
        Ok((rec, n))
    }

    pub fn scan(
        &mut self,
        system: &mut System,
        input: &mut Input,
        base: u64,
        filter: SymbolFilter,
        store: &mut Store,
    ) -> Result<Option<ElfSymbols>, Error> {
        let elf = match ElfSymbols::open_kind(system, input, base, filter.dynamic)? {
            Some(e) => e,
            None => return Ok(None),
        };
        store.truncate(0);
        let count = elf.count();
        let mut r = [0u8; SIZE];
        let mut k = 1;
        while k < count {
            if self.record(system, input, &elf, filter, k, &mut r)? {
                store.add(system, &r).map_err(Error::Window)?;
            }
            k += 1;
        }
        if !filter.unsorted {
            self.sort(system, input, &elf, filter, store)?;
        } else if filter.reverse {
            let n = store.length();
            let mut i = 0;
            while i < n / 2 {
                swap(system, store, i, n - 1 - i)?;
                i += 1;
            }
        }
        Ok(Some(elf))
    }

    fn before(
        &mut self,
        system: &mut System,
        input: &mut Input,
        elf: &ElfSymbols,
        filter: SymbolFilter,
        a: &[u8; SIZE],
        b: &[u8; SIZE],
    ) -> Result<bool, Error> {
        let mut order = 0i32;
        if filter.size_sort {
            let (sa, sb) = (Field::get(a, 8, 8), Field::get(b, 8, 8));
            if sa != sb {
                order = if sa < sb { -1 } else { 1 };
            }
        } else if filter.numeric {
            let (ua, ub) = (a[29] != 0, b[29] != 0);
            if ua != ub {
                order = if ua { -1 } else { 1 };
            } else if !ua && Field::get(a, 0, 8) != Field::get(b, 0, 8) {
                order = if Field::get(a, 0, 8) < Field::get(b, 0, 8) {
                    -1
                } else {
                    1
                };
            }
        }
        if order == 0 {
            order = self.names(system, input, elf, a, b)?;
        }
        if order == 0 {
            let (ia, ib) = (Field::get(a, 24, 4) as u32, Field::get(b, 24, 4) as u32);
            return Ok(ia < ib);
        }
        Ok(if filter.reverse { order > 0 } else { order < 0 })
    }

    fn names(
        &mut self,
        system: &mut System,
        input: &mut Input,
        elf: &ElfSymbols,
        a: &[u8; SIZE],
        b: &[u8; SIZE],
    ) -> Result<i32, Error> {
        let (na, nb) = (Field::get(a, 20, 4) as usize, Field::get(b, 20, 4) as usize);
        let pa = if na < PREFIX { na } else { PREFIX };
        let pb = if nb < PREFIX { nb } else { PREFIX };
        let c = compare(
            &a[SIZE - PREFIX..SIZE - PREFIX + pa],
            &b[SIZE - PREFIX..SIZE - PREFIX + pb],
        );
        if c != 0 || na <= PREFIX && nb <= PREFIX {
            return Ok(c);
        }
        let la = match elf.name(system, input, Field::get(a, 16, 4) as u32, &mut self.first) {
            Ok(n) => n,
            Err(Error::Limit) => NAME,
            Err(e) => return Err(e),
        };
        let lb = match elf.name(
            system,
            input,
            Field::get(b, 16, 4) as u32,
            &mut self.second,
        ) {
            Ok(n) => n,
            Err(Error::Limit) => NAME,
            Err(e) => return Err(e),
        };
        Ok(compare(&self.first[..la], &self.second[..lb]))
    }

    fn record(
        &mut self,
        system: &mut System,
        input: &mut Input,
        elf: &ElfSymbols,
        filter: SymbolFilter,
        index: u64,
        out: &mut [u8; SIZE],
    ) -> Result<bool, Error> {
        let s = elf.symbol(system, input, index)?;
        let letter = elf.letter(system, input, &s)?;
        if letter == 0 || s.name == 0 && s.section == Symbol::UNDEFINED {
            return Ok(false);
        }
        let undefined = letter == b'U' || letter == b'w' || letter == b'v';
        let global = letter.is_ascii_uppercase()
            || letter == b'w'
            || letter == b'v'
            || letter == b'i'
            || letter == b'u';
        if filter.undefined_only && !undefined
            || filter.defined_only && undefined
            || filter.extern_only && !global
        {
            return Ok(false);
        }
        let n = match elf.name(system, input, s.name, &mut self.first) {
            Ok(n) => n,
            Err(Error::Limit) => NAME,
            Err(e) => return Err(e),
        };
        let name = &self.first[..n];
        if !filter.special_syms
            && s.binding == Binding::Local
            && (name.starts_with(b"$x") || name.starts_with(b"$d") || name.starts_with(b".L"))
        {
            return Ok(false);
        }
        let rec = SymbolRecord::new(
            s.value,
            s.size,
            s.name,
            n as u32,
            index as u32,
            letter,
            undefined,
        );
        rec.encode(name, out);
        Ok(true)
    }

    fn sift(
        &mut self,
        system: &mut System,
        input: &mut Input,
        elf: &ElfSymbols,
        filter: SymbolFilter,
        store: &mut Store,
        range: (u64, u64),
    ) -> Result<(), Error> {
        let mut root = range.0;
        let end = range.1;
        let mut a = [0u8; SIZE];
        let mut b = [0u8; SIZE];
        loop {
            let mut child = 2 * root + 1;
            if child >= end {
                return Ok(());
            }
            if child + 1 < end {
                store.get(system, child, &mut a).map_err(Error::Window)?;
                store
                    .get(system, child + 1, &mut b)
                    .map_err(Error::Window)?;
                if self.before(system, input, elf, filter, &a, &b)? {
                    child += 1;
                }
            }
            store.get(system, root, &mut a).map_err(Error::Window)?;
            store.get(system, child, &mut b).map_err(Error::Window)?;
            if !self.before(system, input, elf, filter, &a, &b)? {
                return Ok(());
            }
            store.set(system, root, &b).map_err(Error::Window)?;
            store.set(system, child, &a).map_err(Error::Window)?;
            root = child;
        }
    }

    fn sort(
        &mut self,
        system: &mut System,
        input: &mut Input,
        elf: &ElfSymbols,
        filter: SymbolFilter,
        store: &mut Store,
    ) -> Result<(), Error> {
        let n = store.length();
        if n < 2 {
            return Ok(());
        }
        let mut start = n / 2;
        while start > 0 {
            start -= 1;
            self.sift(system, input, elf, filter, store, (start, n))?;
        }
        let mut end = n - 1;
        while end > 0 {
            swap(system, store, 0, end)?;
            self.sift(system, input, elf, filter, store, (0, end))?;
            end -= 1;
        }
        Ok(())
    }
}

fn compare(a: &[u8], b: &[u8]) -> i32 {
    let mut i = 0;
    while i < a.len() && i < b.len() {
        if a[i] != b[i] {
            return if a[i] < b[i] { -1 } else { 1 };
        }
        i += 1;
    }
    if a.len() == b.len() {
        0
    } else if a.len() < b.len() {
        -1
    } else {
        1
    }
}

fn swap(system: &mut System, store: &mut Store, i: u64, j: u64) -> Result<(), Error> {
    let mut a = [0u8; SIZE];
    let mut b = [0u8; SIZE];
    store.get(system, i, &mut a).map_err(Error::Window)?;
    store.get(system, j, &mut b).map_err(Error::Window)?;
    store.set(system, i, &b).map_err(Error::Window)?;
    store.set(system, j, &a).map_err(Error::Window)
}
