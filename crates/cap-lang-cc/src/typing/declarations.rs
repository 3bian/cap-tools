// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::window::store::Store;
use cap_infer::codec::{NAME_WIDTH, put_name, take_name};
use cap_infer::text::Name;

use crate::typing::fault::Fault;

const BUCKETS: usize = 16384;
const FIELD_WIDTH: usize = NAME_WIDTH + 20;
const MARK_WIDTH: usize = NAME_WIDTH + 4;
const NO_LINK: u32 = u32::MAX;
const WIDTH: usize = 2 * NAME_WIDTH + 1 + 4 + 8 + 4;

pub struct Declarations {
    entries: Store,
    fields: Store,
    defined: Store,
    written: Store,
    entry_heads: [u32; BUCKETS],
    field_heads: [u32; BUCKETS],
    field_name_heads: [u32; BUCKETS],
    defined_heads: [u32; BUCKETS],
    written_heads: [u32; BUCKETS],
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Entry {
    pub name: Name,
    pub cap: Name,
    pub meaning: Meaning,
    pub ty: u32,
    pub value: i64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Field {
    pub record: u32,
    pub name: Name,
    pub ty: u32,
    pub offset: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Meaning {
    Typedef,
    Global,
    Function,
    Constant,
    ConstGlobal,
}

impl Declarations {
    pub fn field_count(&self) -> u64 {
        self.fields.length()
    }

    pub fn field_edge(&mut self, system: &mut System, idx: u64) -> Result<(u32, u32), Fault> {
        let mut b = [0u8; FIELD_WIDTH];
        if let Err(e) = self.fields.get(system, idx, &mut b) {
            return Err(window(e));
        }
        let record = cap_common::text::field::Field::get32(&b, 0);
        let ty = cap_common::text::field::Field::get32(&b, 4 + NAME_WIDTH);
        Ok((record, ty))
    }

    pub fn finish(&mut self, system: &mut System) {
        self.entries.finish(system);
        self.fields.finish(system);
        self.defined.finish(system);
        self.written.finish(system);
    }

    pub fn has_fields(&mut self, system: &mut System, record: u32) -> Result<bool, Fault> {
        let h = hash_record(record);
        let mut idx = self.field_heads[h];
        let mut b = [0u8; FIELD_WIDTH];
        while idx != NO_LINK {
            if let Err(e) = self.fields.get(system, idx as u64, &mut b) {
                return Err(window(e));
            }
            if cap_common::text::field::Field::get32(&b, 0) == record {
                return Ok(true);
            }
            idx = cap_common::text::field::Field::get32(&b, 12 + NAME_WIDTH);
        }
        Ok(false)
    }

    pub fn lengths(&self) -> (u64, u64, u64) {
        (
            self.entries.length(),
            self.fields.length(),
            self.written.length(),
        )
    }

    pub fn mark(&mut self, system: &mut System, name: &Name, written: bool) -> Result<(), Fault> {
        let h = hash_bytes(name.get());
        let (store, heads) = if written {
            (&mut self.written, &mut self.written_heads)
        } else {
            (&mut self.defined, &mut self.defined_heads)
        };
        let prev = heads[h];
        let idx = store.length() as u32;
        let mut b = [0u8; MARK_WIDTH];
        put_name(&mut b, 0, name);
        cap_common::text::field::Field::put32(&mut b, NAME_WIDTH, prev);
        match store.add(system, &b) {
            Ok(_) => {
                heads[h] = idx;
                Ok(())
            }
            Err(e) => Err(window(e)),
        }
    }

    pub fn marked(
        &mut self,
        system: &mut System,
        name: &Name,
        written: bool,
    ) -> Result<bool, Fault> {
        let h = hash_bytes(name.get());
        let (store, head) = if written {
            (&mut self.written, self.written_heads[h])
        } else {
            (&mut self.defined, self.defined_heads[h])
        };
        let mut idx = head;
        let mut b = [0u8; MARK_WIDTH];
        while idx != NO_LINK {
            if let Err(e) = store.get(system, idx as u64, &mut b) {
                return Err(window(e));
            }
            if take_name(&b, 0) == *name {
                return Ok(true);
            }
            idx = cap_common::text::field::Field::get32(&b, NAME_WIDTH);
        }
        Ok(false)
    }

    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Result<Declarations, Fault> {
        let pages = if pages == cap_common::window::window::DEFAULT_PAGES {
            128
        } else {
            pages
        };
        let entries = match Store::new(system, directory, WIDTH, pages) {
            Ok(s) => s,
            Err(e) => return Err(window(e)),
        };
        let fields = match Store::new(system, directory, FIELD_WIDTH, pages) {
            Ok(s) => s,
            Err(e) => return Err(window(e)),
        };
        let defined = match Store::new(system, directory, MARK_WIDTH, pages) {
            Ok(s) => s,
            Err(e) => return Err(window(e)),
        };
        let written = match Store::new(system, directory, MARK_WIDTH, pages) {
            Ok(s) => s,
            Err(e) => return Err(window(e)),
        };
        Ok(Declarations {
            entries,
            fields,
            defined,
            written,
            entry_heads: [NO_LINK; BUCKETS],
            field_heads: [NO_LINK; BUCKETS],
            field_name_heads: [NO_LINK; BUCKETS],
            defined_heads: [NO_LINK; BUCKETS],
            written_heads: [NO_LINK; BUCKETS],
        })
    }

    pub fn record_field_types(
        &mut self,
        system: &mut System,
        record: u32,
        cursor: &mut u32,
        out: &mut [u32],
    ) -> Result<usize, Fault> {
        let mut idx = if *cursor == u32::MAX - 1 {
            self.field_heads[hash_record(record)]
        } else {
            *cursor
        };
        let mut b = [0u8; FIELD_WIDTH];
        let mut n = 0usize;
        while idx != NO_LINK && n < out.len() {
            if let Err(e) = self.fields.get(system, idx as u64, &mut b) {
                return Err(window(e));
            }
            if cap_common::text::field::Field::get32(&b, 0) == record {
                out[n] = cap_common::text::field::Field::get32(&b, 4 + NAME_WIDTH);
                n += 1;
            }
            idx = cap_common::text::field::Field::get32(&b, 12 + NAME_WIDTH);
        }
        *cursor = idx;
        Ok(n)
    }

    pub fn truncate(&mut self, system: &mut System, lengths: (u64, u64, u64)) {
        if self.entries.length() > lengths.0 {
            let mut b = [0u8; WIDTH];
            let mut k = 0;
            while k < BUCKETS {
                while self.entry_heads[k] != NO_LINK && (self.entry_heads[k] as u64) >= lengths.0 {
                    if self
                        .entries
                        .get(system, self.entry_heads[k] as u64, &mut b)
                        .is_err()
                    {
                        self.entry_heads[k] = NO_LINK;
                        break;
                    }
                    self.entry_heads[k] =
                        cap_common::text::field::Field::get32(&b, 2 * NAME_WIDTH + 13);
                }
                k += 1;
            }
            self.entries.truncate(lengths.0);
        }
        if self.fields.length() > lengths.1 {
            let mut b = [0u8; FIELD_WIDTH];
            let mut k = 0;
            while k < BUCKETS {
                while self.field_heads[k] != NO_LINK && (self.field_heads[k] as u64) >= lengths.1 {
                    if self
                        .fields
                        .get(system, self.field_heads[k] as u64, &mut b)
                        .is_err()
                    {
                        self.field_heads[k] = NO_LINK;
                        break;
                    }
                    self.field_heads[k] =
                        cap_common::text::field::Field::get32(&b, 12 + NAME_WIDTH);
                }
                while self.field_name_heads[k] != NO_LINK
                    && (self.field_name_heads[k] as u64) >= lengths.1
                {
                    if self
                        .fields
                        .get(system, self.field_name_heads[k] as u64, &mut b)
                        .is_err()
                    {
                        self.field_name_heads[k] = NO_LINK;
                        break;
                    }
                    self.field_name_heads[k] =
                        cap_common::text::field::Field::get32(&b, 16 + NAME_WIDTH);
                }
                k += 1;
            }
            self.fields.truncate(lengths.1);
        }
        if self.written.length() > lengths.2 {
            let mut b = [0u8; MARK_WIDTH];
            let mut k = 0;
            while k < BUCKETS {
                while self.written_heads[k] != NO_LINK
                    && (self.written_heads[k] as u64) >= lengths.2
                {
                    if self
                        .written
                        .get(system, self.written_heads[k] as u64, &mut b)
                        .is_err()
                    {
                        self.written_heads[k] = NO_LINK;
                        break;
                    }
                    self.written_heads[k] = cap_common::text::field::Field::get32(&b, NAME_WIDTH);
                }
                k += 1;
            }
            self.written.truncate(lengths.2);
        }
    }

    pub(crate) fn add(&mut self, system: &mut System, e: &Entry) -> Result<(), Fault> {
        let h = hash_bytes(e.name.get());
        let prev = self.entry_heads[h];
        let idx = self.entries.length() as u32;
        match self.entries.add(system, &encode(e, prev)) {
            Ok(_) => {
                self.entry_heads[h] = idx;
                Ok(())
            }
            Err(e) => Err(window(e)),
        }
    }

    pub(crate) fn add_field(&mut self, system: &mut System, f: &Field) -> Result<(), Fault> {
        let h = hash_record(f.record);
        let hn = hash_record_name(f.record, f.name.get());
        let prev = self.field_heads[h];
        let prev_name = self.field_name_heads[hn];
        let idx = self.fields.length() as u32;
        let mut b = [0u8; FIELD_WIDTH];
        cap_common::text::field::Field::put32(&mut b, 0, f.record);
        put_name(&mut b, 4, &f.name);
        cap_common::text::field::Field::put32(&mut b, 4 + NAME_WIDTH, f.ty);
        cap_common::text::field::Field::put32(&mut b, 8 + NAME_WIDTH, f.offset);
        cap_common::text::field::Field::put32(&mut b, 12 + NAME_WIDTH, prev);
        cap_common::text::field::Field::put32(&mut b, 16 + NAME_WIDTH, prev_name);
        match self.fields.add(system, &b) {
            Ok(_) => {
                self.field_heads[h] = idx;
                self.field_name_heads[hn] = idx;
                Ok(())
            }
            Err(e) => Err(window(e)),
        }
    }

    pub(crate) fn field(
        &mut self,
        system: &mut System,
        record: u32,
        name: &Name,
    ) -> Result<Option<Field>, Fault> {
        let hn = hash_record_name(record, name.get());
        let mut idx = self.field_name_heads[hn];
        let mut b = [0u8; FIELD_WIDTH];
        let mut found: Option<Field> = None;
        while idx != NO_LINK {
            if let Err(e) = self.fields.get(system, idx as u64, &mut b) {
                return Err(window(e));
            }
            if cap_common::text::field::Field::get32(&b, 0) == record && take_name(&b, 4) == *name {
                found = Some(Field {
                    record,
                    name: *name,
                    ty: cap_common::text::field::Field::get32(&b, 4 + NAME_WIDTH),
                    offset: cap_common::text::field::Field::get32(&b, 8 + NAME_WIDTH),
                });
            }
            idx = cap_common::text::field::Field::get32(&b, 16 + NAME_WIDTH);
        }
        Ok(found)
    }

    pub(crate) fn find(&mut self, system: &mut System, name: &Name) -> Result<Option<Entry>, Fault> {
        let h = hash_bytes(name.get());
        let mut idx = self.entry_heads[h];
        let mut b = [0u8; WIDTH];
        while idx != NO_LINK {
            if let Err(e) = self.entries.get(system, idx as u64, &mut b) {
                return Err(window(e));
            }
            if take_name(&b, 0) == *name {
                return Ok(Some(decode(&b)));
            }
            idx = cap_common::text::field::Field::get32(&b, 2 * NAME_WIDTH + 13);
        }
        Ok(None)
    }

    pub(crate) fn nth_field(
        &mut self,
        system: &mut System,
        record: u32,
        n: u32,
    ) -> Result<Option<Field>, Fault> {
        let h = hash_record(record);
        let mut idx = self.field_heads[h];
        let mut b = [0u8; FIELD_WIDTH];
        let mut total = 0u32;
        while idx != NO_LINK {
            if let Err(e) = self.fields.get(system, idx as u64, &mut b) {
                return Err(window(e));
            }
            if cap_common::text::field::Field::get32(&b, 0) == record {
                total += 1;
            }
            idx = cap_common::text::field::Field::get32(&b, 12 + NAME_WIDTH);
        }
        if n >= total {
            return Ok(None);
        }
        let target = total - 1 - n;
        let mut seen = 0u32;
        idx = self.field_heads[h];
        while idx != NO_LINK {
            if let Err(e) = self.fields.get(system, idx as u64, &mut b) {
                return Err(window(e));
            }
            if cap_common::text::field::Field::get32(&b, 0) == record {
                if seen == target {
                    return Ok(Some(Field {
                        record,
                        name: take_name(&b, 4),
                        ty: cap_common::text::field::Field::get32(&b, 4 + NAME_WIDTH),
                        offset: cap_common::text::field::Field::get32(&b, 8 + NAME_WIDTH),
                    }));
                }
                seen += 1;
            }
            idx = cap_common::text::field::Field::get32(&b, 12 + NAME_WIDTH);
        }
        Ok(None)
    }
}

impl Meaning {
    fn code(self) -> u8 {
        match self {
            Meaning::Typedef => 0,
            Meaning::Global => 1,
            Meaning::Function => 2,
            Meaning::Constant => 3,
            Meaning::ConstGlobal => 4,
        }
    }

    fn from(b: u8) -> Meaning {
        match b {
            0 => Meaning::Typedef,
            1 => Meaning::Global,
            2 => Meaning::Function,
            3 => Meaning::Constant,
            _ => Meaning::ConstGlobal,
        }
    }
}

fn decode(b: &[u8]) -> Entry {
    Entry {
        name: take_name(b, 0),
        cap: take_name(b, NAME_WIDTH),
        meaning: Meaning::from(b[2 * NAME_WIDTH]),
        ty: cap_common::text::field::Field::get32(b, 2 * NAME_WIDTH + 1),
        value: cap_common::text::field::Field::get64(b, 2 * NAME_WIDTH + 5) as i64,
    }
}

fn encode(e: &Entry, prev: u32) -> [u8; WIDTH] {
    let mut b = [0u8; WIDTH];
    put_name(&mut b, 0, &e.name);
    put_name(&mut b, NAME_WIDTH, &e.cap);
    b[2 * NAME_WIDTH] = e.meaning.code();
    cap_common::text::field::Field::put32(&mut b, 2 * NAME_WIDTH + 1, e.ty);
    cap_common::text::field::Field::put64(&mut b, 2 * NAME_WIDTH + 5, e.value as u64);
    cap_common::text::field::Field::put32(&mut b, 2 * NAME_WIDTH + 13, prev);
    b
}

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

fn hash_record(record: u32) -> usize {
    (record.wrapping_mul(2654435761) as usize) & (BUCKETS - 1)
}

fn hash_record_name(record: u32, name: &[u8]) -> usize {
    let mut h: u32 = 2166136261 ^ record;
    h = h.wrapping_mul(16777619);
    let mut i = 0;
    while i < name.len() {
        h ^= name[i] as u32;
        h = h.wrapping_mul(16777619);
        i += 1;
    }
    (h as usize) & (BUCKETS - 1)
}

fn window(e: cap_common::window::error::Error) -> Fault {
    Fault::window(e)
}
