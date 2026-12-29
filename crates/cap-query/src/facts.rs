// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod row;
pub mod table;

mod stream;

use cap_common::facts::reader::Reader as FactReader;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader as Lisp;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::text::field::Field;
use cap_common::text::hash::Hash;
use cap_common::text::name::Name;
use cap_common::text::names::Names;
use cap_common::window::input::Input;
use cap_common::window::store::Store;

pub use crate::facts::row::Row;
pub use crate::facts::table::Table;
use crate::problem::{Problem, window};
use crate::value::Value;
use crate::word::Word;

pub const DIRECTORY: usize = 1024;
pub const NONE: u64 = u64::MAX;
pub const TABLES: usize = 64;
pub const TEXT: usize = 16384;
pub const WIDTH: usize = 32;
const FIRST_BUCKETS: u64 = 4096;
const PAGES: u32 = 4;
const RECORD: usize = 24 + WIDTH * 8;

pub struct Facts {
    pub tables: [Table; TABLES],
    pub count: usize,
    store: Store,
    heads: Store,
    buckets: u64,
    pub names: Names,
    directory: [u8; DIRECTORY],
    directory_length: usize,
}

impl Facts {
    pub fn compare(
        &mut self,
        system: &mut System,
        a: Value,
        b: Value,
    ) -> Result<Option<i32>, Problem> {
        if a.textual() && b.textual() {
            if a.number == b.number {
                return Ok(Some(0));
            }
            let mut x = [0u8; TEXT];
            let mut y = [0u8; TEXT];
            let n = self.text(system, a.bits(), &mut x)?;
            let m = self.text(system, b.bits(), &mut y)?;
            let n = if n > TEXT { TEXT } else { n };
            let m = if m > TEXT { TEXT } else { m };
            let mut i = 0;
            while i < n && i < m {
                if x[i] != y[i] {
                    return Ok(Some(if x[i] < y[i] { -1 } else { 1 }));
                }
                i += 1;
            }
            return Ok(Some(if n < m {
                -1
            } else if n > m {
                1
            } else {
                0
            }));
        }
        if a.class != b.class {
            return Ok(None);
        }
        Ok(Some(if a.number < b.number {
            -1
        } else if a.number > b.number {
            1
        } else {
            0
        }))
    }

    pub fn create(&mut self, table: Table) -> Result<usize, Problem> {
        if self.count == TABLES {
            return Err(Problem::new(
                b"Q001",
                &[b"too many relations and views (64)"],
            ));
        }
        let mut t = table;
        if t.keys == 0 || t.keys > t.count {
            t.keys = t.count;
        }
        t.first = NONE;
        t.last = NONE;
        t.rows = 0;
        self.tables[self.count] = t;
        self.count += 1;
        Ok(self.count - 1)
    }

    pub fn directory(&self) -> &[u8] {
        &self.directory[..self.directory_length]
    }

    fn empty(system: &mut System, directory: &[u8], buckets: u64) -> Result<Store, Problem> {
        let mut heads = match Store::new(system, directory, 8, PAGES) {
            Ok(s) => s,
            Err(e) => return Err(window(e)),
        };
        let mut none = [0u8; 8];
        Field::put64(&mut none, 0, NONE);
        let mut i = 0;
        while i < buckets {
            if let Err(e) = heads.add(system, &none) {
                return Err(window(e));
            }
            i += 1;
        }
        Ok(heads)
    }

    pub fn find(
        &mut self,
        system: &mut System,
        table: usize,
        values: &[u64],
    ) -> Result<Option<u64>, Problem> {
        let keys = self.tables[table].keys;
        let bucket = key_hash(table, &values[..keys]) % self.buckets;
        let mut at = self.head(system, bucket)?;
        while at != NONE {
            let row = self.row(system, at)?;
            if row.table as usize == table && row.values[..keys] == values[..keys] {
                return Ok(Some(at));
            }
            at = row.chain;
        }
        Ok(None)
    }

    pub fn finish(&mut self, system: &mut System) {
        self.store.finish(system);
        self.heads.finish(system);
        self.names.finish(system);
    }

    fn head(&mut self, system: &mut System, bucket: u64) -> Result<u64, Problem> {
        let mut b = [0u8; 8];
        match self.heads.get(system, bucket, &mut b) {
            Ok(()) => Ok(Field::get64(&b, 0)),
            Err(e) => Err(window(e)),
        }
    }

    pub fn insert(
        &mut self,
        system: &mut System,
        table: usize,
        values: &[u64],
    ) -> Result<(u64, bool), Problem> {
        if let Some(at) = self.find(system, table, values)? {
            return Ok((at, false));
        }
        if self.store.length() >= self.buckets * 2 {
            let b = self.buckets * 2;
            self.reindex(system, b)?;
        }
        let keys = self.tables[table].keys;
        let bucket = key_hash(table, &values[..keys]) % self.buckets;
        let mut row = Row {
            table: table as u32,
            next: NONE,
            chain: self.head(system, bucket)?,
            values: [0; WIDTH],
        };
        let mut i = 0;
        while i < values.len() && i < WIDTH {
            row.values[i] = values[i];
            i += 1;
        }
        let index = match self.store.add(system, &encode(&row)) {
            Ok(i) => i,
            Err(e) => return Err(window(e)),
        };
        self.set_head(system, bucket, index)?;
        let last = self.tables[table].last;
        if last == NONE {
            self.tables[table].first = index;
        } else {
            let mut l = self.row(system, last)?;
            l.next = index;
            self.put(system, last, &l)?;
        }
        self.tables[table].last = index;
        self.tables[table].rows += 1;
        Ok((index, true))
    }

    pub fn intern(&mut self, system: &mut System, text: &[u8]) -> Result<u64, Problem> {
        let mut directory = [0u8; DIRECTORY];
        let n = self.directory_length;
        directory[..n].copy_from_slice(&self.directory[..n]);
        match self.names.add(system, &directory[..n], text) {
            Ok(name) => Ok(name.index as u64),
            Err(e) => Err(window(e)),
        }
    }

    pub fn known(&mut self, system: &mut System, text: &[u8]) -> Result<Option<u64>, Problem> {
        match self.names.find(system, text) {
            Ok(Some(name)) => Ok(Some(name.index as u64)),
            Ok(None) => Ok(None),
            Err(e) => Err(window(e)),
        }
    }

    pub fn mark(&self) -> (usize, u64) {
        (self.count, self.store.length())
    }

    pub fn new(system: &mut System, directory: &[u8]) -> Result<Facts, Problem> {
        if directory.len() > DIRECTORY {
            return Err(Problem::new(
                b"C006",
                &[b"the temporary directory name is too long"],
            ));
        }
        let store = match Store::new(system, directory, RECORD, PAGES) {
            Ok(s) => s,
            Err(e) => return Err(window(e)),
        };
        let heads = Facts::empty(system, directory, FIRST_BUCKETS)?;
        let names = match Names::new(system, directory, PAGES) {
            Ok(n) => n,
            Err(e) => return Err(window(e)),
        };
        let mut d = [0u8; DIRECTORY];
        d[..directory.len()].copy_from_slice(directory);
        Ok(Facts {
            tables: [Table::new(Word::empty()); TABLES],
            count: 0,
            store,
            heads,
            buckets: FIRST_BUCKETS,
            names,
            directory: d,
            directory_length: directory.len(),
        })
    }

    fn put(&mut self, system: &mut System, index: u64, row: &Row) -> Result<(), Problem> {
        match self.store.set(system, index, &encode(row)) {
            Ok(()) => Ok(()),
            Err(e) => Err(window(e)),
        }
    }

    pub fn read(&mut self, system: &mut System, path: &[u8]) -> Result<(), Problem> {
        let file = match system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => return Err(Problem::new(b"C006", &[b"cannot open `", path, b"`"])),
        };
        let result = self.read_file(system, file);
        system.close(file);
        result
    }

    pub fn read_file(
        &mut self,
        system: &mut System,
        file: cap_common::system::file::File,
    ) -> Result<(), Problem> {
        let input = match Input::new(system, file, None, PAGES) {
            Ok(i) => i,
            Err(e) => return Err(window(e)),
        };
        let nodes = match Nodes::new(system, self.directory(), PAGES) {
            Ok(n) => n,
            Err(e) => return Err(Problem::lisp(e)),
        };
        let mut reader = FactReader::new(Lisp::new(input, 0, Limits::new()), nodes);
        let result = self.stream(system, &mut reader);
        reader.nodes.finish(system);
        reader.lisp.input.finish();
        result
    }

    fn reindex(&mut self, system: &mut System, buckets: u64) -> Result<(), Problem> {
        let mut directory = [0u8; DIRECTORY];
        let n = self.directory_length;
        directory[..n].copy_from_slice(&self.directory[..n]);
        let heads = Facts::empty(system, &directory[..n], buckets)?;
        self.heads.finish(system);
        self.heads = heads;
        self.buckets = buckets;
        let mut index = 0;
        while index < self.store.length() {
            let mut row = self.row(system, index)?;
            let t = self.tables[row.table as usize];
            let bucket = key_hash(row.table as usize, &row.values[..t.keys]) % buckets;
            row.chain = self.head(system, bucket)?;
            self.put(system, index, &row)?;
            self.set_head(system, bucket, index)?;
            index += 1;
        }
        Ok(())
    }

    pub fn rollback(&mut self, system: &mut System, mark: (usize, u64)) -> Result<(), Problem> {
        if mark.0 == self.count && mark.1 == self.store.length() {
            return Ok(());
        }
        self.count = mark.0;
        self.store.truncate(mark.1);
        self.reindex(system, self.buckets)
    }

    pub fn row(&mut self, system: &mut System, index: u64) -> Result<Row, Problem> {
        let mut b = [0u8; RECORD];
        match self.store.get(system, index, &mut b) {
            Ok(()) => Ok(decode(&b)),
            Err(e) => Err(window(e)),
        }
    }

    fn set_head(&mut self, system: &mut System, bucket: u64, index: u64) -> Result<(), Problem> {
        let mut b = [0u8; 8];
        Field::put64(&mut b, 0, index);
        match self.heads.set(system, bucket, &b) {
            Ok(()) => Ok(()),
            Err(e) => Err(window(e)),
        }
    }

    pub fn table(&self, name: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.count {
            if self.tables[i].name.get() == name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn text(
        &mut self,
        system: &mut System,
        number: u64,
        out: &mut [u8],
    ) -> Result<usize, Problem> {
        match self.names.get(
            system,
            Name {
                index: number as u32,
            },
            out,
        ) {
            Ok(n) => Ok(n),
            Err(e) => Err(window(e)),
        }
    }

    pub fn update(
        &mut self,
        system: &mut System,
        index: u64,
        values: &[u64],
    ) -> Result<(), Problem> {
        let mut row = self.row(system, index)?;
        let keys = self.tables[row.table as usize].keys;
        self.tables[row.table as usize].edits += 1;
        let mut i = keys;
        while i < values.len() && i < WIDTH {
            row.values[i] = values[i];
            i += 1;
        }
        self.put(system, index, &row)
    }
}

fn decode(b: &[u8; RECORD]) -> Row {
    let mut row = Row {
        table: Field::get64(b, 0) as u32,
        next: Field::get64(b, 8),
        chain: Field::get64(b, 16),
        values: [0; WIDTH],
    };
    let mut i = 0;
    while i < WIDTH {
        row.values[i] = Field::get64(b, 24 + 8 * i);
        i += 1;
    }
    row
}

fn encode(row: &Row) -> [u8; RECORD] {
    let mut b = [0u8; RECORD];
    Field::put64(&mut b, 0, row.table as u64);
    Field::put64(&mut b, 8, row.next);
    Field::put64(&mut b, 16, row.chain);
    let mut i = 0;
    while i < WIDTH {
        Field::put64(&mut b, 24 + 8 * i, row.values[i]);
        i += 1;
    }
    b
}

fn key_hash(table: usize, values: &[u64]) -> u64 {
    let mut h = Hash::new();
    let mut b = [0u8; 8];
    Field::put64(&mut b, 0, table as u64);
    h.add(&b);
    let mut i = 0;
    while i < values.len() {
        Field::put64(&mut b, 0, values[i]);
        h.add(&b);
        i += 1;
    }
    h.finish()
}
