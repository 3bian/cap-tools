// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::text::hash::Hash;
use cap_common::window::store::Store;

use crate::facts::{Facts, NONE, WIDTH};
use crate::problem::{Problem, window};
use cap_common::text::field::Field;

pub const INDEXES: usize = 8;
const PAGES: u32 = 4;
const DIRECTORY: usize = 1024;

fn hash(values: &[u64]) -> u64 {
    let mut h = Hash::new();
    let mut b = [0u8; 8];
    let mut i = 0;
    while i < values.len() {
        Field::put64(&mut b, 0, values[i]);
        h.add(&b);
        i += 1;
    }
    h.finish()
}

pub struct Index {
    pub table: usize,
    pub width: usize,
    rows: u64,
    first: u64,
    last: u64,
    edits: u64,
    buckets: u64,
    heads: Store,
    links: Store,
}

impl Index {
    fn link(&mut self, system: &mut System, i: u64) -> Result<(u64, u64), Problem> {
        let mut b = [0u8; 16];
        match self.links.get(system, i, &mut b) {
            Ok(()) => Ok((Field::get64(&b, 0), Field::get64(&b, 8))),
            Err(e) => Err(window(e)),
        }
    }

    fn head(&mut self, system: &mut System, bucket: u64) -> Result<(u64, u64), Problem> {
        let mut b = [0u8; 16];
        match self.heads.get(system, bucket, &mut b) {
            Ok(()) => Ok((Field::get64(&b, 0), Field::get64(&b, 8))),
            Err(e) => Err(window(e)),
        }
    }

    fn set(store: &mut Store, system: &mut System, i: u64, a: u64, b: u64) -> Result<(), Problem> {
        let mut r = [0u8; 16];
        Field::put64(&mut r, 0, a);
        Field::put64(&mut r, 8, b);
        match store.set(system, i, &r) {
            Ok(()) => Ok(()),
            Err(e) => Err(window(e)),
        }
    }

    fn build(
        system: &mut System,
        facts: &mut Facts,
        table: usize,
        width: usize,
        read: &mut u64,
    ) -> Result<Index, Problem> {
        let mut directory = [0u8; DIRECTORY];
        let d = facts.directory();
        let n = if d.len() > DIRECTORY {
            DIRECTORY
        } else {
            d.len()
        };
        directory[..n].copy_from_slice(&d[..n]);
        let t = facts.tables[table];
        let mut buckets = 16u64;
        while buckets < t.rows {
            buckets *= 2;
        }
        let mut heads = match Store::new(system, &directory[..n], 16, PAGES) {
            Ok(s) => s,
            Err(e) => return Err(window(e)),
        };
        let links = match Store::new(system, &directory[..n], 16, PAGES) {
            Ok(s) => s,
            Err(e) => return Err(window(e)),
        };
        let mut empty = [0u8; 16];
        Field::put64(&mut empty, 0, NONE);
        Field::put64(&mut empty, 8, NONE);
        let mut i = 0;
        while i < buckets {
            if let Err(e) = heads.add(system, &empty) {
                return Err(window(e));
            }
            i += 1;
        }
        let mut x = Index {
            table,
            width,
            rows: t.rows,
            first: t.first,
            last: t.last,
            edits: t.edits,
            buckets,
            heads,
            links,
        };
        let mut at = t.first;
        while at != NONE {
            let r = facts.row(system, at)?;
            *read += 1;
            let bucket = hash(&r.values[..width]) % buckets;
            let mut entry = [0u8; 16];
            Field::put64(&mut entry, 0, at);
            Field::put64(&mut entry, 8, NONE);
            let link = match x.links.add(system, &entry) {
                Ok(l) => l,
                Err(e) => return Err(window(e)),
            };
            let (first, last) = x.head(system, bucket)?;
            if first == NONE {
                Index::set(&mut x.heads, system, bucket, link, link)?;
            } else {
                let (row, _) = x.link(system, last)?;
                Index::set(&mut x.links, system, last, row, link)?;
                Index::set(&mut x.heads, system, bucket, first, link)?;
            }
            at = r.next;
        }
        Ok(x)
    }

    pub fn start(&mut self, system: &mut System, values: &[u64]) -> Result<u64, Problem> {
        let bucket = hash(&values[..self.width]) % self.buckets;
        Ok(self.head(system, bucket)?.0)
    }

    pub fn next(&mut self, system: &mut System, i: u64) -> Result<(u64, u64), Problem> {
        self.link(system, i)
    }

    fn current(&self, facts: &Facts) -> bool {
        let t = &facts.tables[self.table];
        t.rows == self.rows && t.first == self.first && t.last == self.last && t.edits == self.edits
    }

    fn finish(&mut self, system: &mut System) {
        self.heads.finish(system);
        self.links.finish(system);
    }
}

pub struct Indexes {
    slots: [Option<Index>; INDEXES],
    pub read: u64,
}

impl Indexes {
    pub fn new() -> Indexes {
        Indexes {
            slots: [None, None, None, None, None, None, None, None],
            read: 0,
        }
    }

    pub fn clear(&mut self, system: &mut System) {
        let mut i = 0;
        while i < INDEXES {
            if let Some(x) = &mut self.slots[i] {
                x.finish(system);
            }
            self.slots[i] = None;
            i += 1;
        }
    }

    pub fn get(
        &mut self,
        system: &mut System,
        facts: &mut Facts,
        table: usize,
        width: usize,
    ) -> Result<Option<usize>, Problem> {
        let mut free = INDEXES;
        let mut i = 0;
        while i < INDEXES {
            match &mut self.slots[i] {
                Some(x) if x.table == table && x.width == width => {
                    if x.current(facts) {
                        return Ok(Some(i));
                    }
                    x.finish(system);
                    self.slots[i] = None;
                    free = i;
                }
                None if free == INDEXES => free = i,
                _ => {}
            }
            i += 1;
        }
        if free == INDEXES {
            return Ok(None);
        }
        let x = Index::build(system, facts, table, width, &mut self.read)?;
        self.slots[free] = Some(x);
        Ok(Some(free))
    }

    pub fn index(&mut self, slot: usize) -> Option<&mut Index> {
        match &mut self.slots[slot] {
            Some(x) => Some(x),
            None => None,
        }
    }
}

pub fn prefix(bound: &[bool; WIDTH], count: usize) -> usize {
    let mut p = 0;
    while p < count && bound[p] {
        p += 1;
    }
    p
}
