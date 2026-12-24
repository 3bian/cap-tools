// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::text::bytes::Bytes;
use cap_common::window::store::Store;
use cap_common_elf::flags::Flags;
use cap_common_elf::relocation_type::RelocationType;
use cap_common_elf::section_type::SectionType;

use crate::fault::Fault;

pub const SECTION_NAME: usize = 256;
pub const MAX_SUBSECTIONS: usize = 256;
pub const NO_GROUP: u32 = u32::MAX;
pub const NONE: u32 = u32::MAX;

const SECTION_WIDTH: usize = 144;
const CHUNK_WIDTH: usize = 24;
const RELOCATION_WIDTH: usize = 40;
const BUCKETS: usize = 4096;

#[derive(Clone, Copy)]
pub struct Recorded {
    pub offset: u64,
    pub target: u32,
    pub section: bool,
    pub kind: RelocationType,
    pub addend: i64,
}

#[derive(Clone, Copy)]
pub struct Section {
    pub name_off: u64,
    pub name_length: usize,
    pub flags: Flags,
    pub kind: SectionType,
    pub align: u64,
    pub offset: u64,
    pub size: u64,
    pub index: u32,
    pub rela: u32,
    pub symbol: u32,
    pub parent: usize,
    pub sub: i64,
    pub base: u64,
    pub total: u64,
    pub group: u32,
    pub comdat: bool,
    pub group_index: u32,
    pub name_str: u32,
    pub rela_name_str: u32,
    pub next_bucket: u32,
    pub next_child: u32,
    pub chunk_head: u32,
    pub chunk_tail: u32,
    pub reloc_head: u32,
    pub reloc_tail: u32,
    pub reloc_count: u64,
}

impl Section {
    pub fn relocation_count(&self) -> u64 {
        self.reloc_count
    }
}

fn blank() -> Section {
    Section {
        name_off: 0,
        name_length: 0,
        flags: Flags { bits: 0 },
        kind: SectionType::Progbits,
        align: 1,
        offset: 0,
        size: 0,
        index: 0,
        rela: 0,
        symbol: 0,
        parent: 0,
        sub: 0,
        base: 0,
        total: 0,
        group: NO_GROUP,
        comdat: false,
        group_index: 0,
        name_str: 0,
        rela_name_str: 0,
        next_bucket: NONE,
        next_child: NONE,
        chunk_head: NONE,
        chunk_tail: NONE,
        reloc_head: NONE,
        reloc_tail: NONE,
        reloc_count: 0,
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

fn encode_section(s: &Section, b: &mut [u8; SECTION_WIDTH]) {
    put(b, 0, 8, s.name_off);
    put(b, 8, 4, s.name_length as u64);
    put(b, 12, 8, s.flags.bits);
    put(b, 20, 4, s.kind.number() as u64);
    put(b, 24, 8, s.align);
    put(b, 32, 8, s.offset);
    put(b, 40, 8, s.size);
    put(b, 48, 8, s.base);
    put(b, 56, 8, s.total);
    put(b, 64, 4, s.index as u64);
    put(b, 68, 4, s.rela as u64);
    put(b, 72, 4, s.symbol as u64);
    put(b, 76, 4, s.parent as u64);
    put(b, 80, 8, s.sub as u64);
    put(b, 88, 4, s.group as u64);
    put(b, 92, 4, s.group_index as u64);
    put(b, 96, 4, s.name_str as u64);
    put(b, 100, 4, s.rela_name_str as u64);
    put(b, 104, 4, s.next_bucket as u64);
    put(b, 108, 4, s.next_child as u64);
    put(b, 112, 4, s.chunk_head as u64);
    put(b, 116, 4, s.chunk_tail as u64);
    put(b, 120, 4, s.reloc_head as u64);
    put(b, 124, 4, s.reloc_tail as u64);
    put(b, 128, 8, s.reloc_count);
    b[136] = s.comdat as u8;
}

fn decode_section(b: &[u8; SECTION_WIDTH]) -> Section {
    Section {
        name_off: take(b, 0, 8),
        name_length: take(b, 8, 4) as usize,
        flags: Flags {
            bits: take(b, 12, 8),
        },
        kind: SectionType::from_number(take(b, 20, 4) as u32),
        align: take(b, 24, 8),
        offset: take(b, 32, 8),
        size: take(b, 40, 8),
        base: take(b, 48, 8),
        total: take(b, 56, 8),
        index: take(b, 64, 4) as u32,
        rela: take(b, 68, 4) as u32,
        symbol: take(b, 72, 4) as u32,
        parent: take(b, 76, 4) as usize,
        sub: take(b, 80, 8) as i64,
        group: take(b, 88, 4) as u32,
        group_index: take(b, 92, 4) as u32,
        name_str: take(b, 96, 4) as u32,
        rela_name_str: take(b, 100, 4) as u32,
        next_bucket: take(b, 104, 4) as u32,
        next_child: take(b, 108, 4) as u32,
        chunk_head: take(b, 112, 4) as u32,
        chunk_tail: take(b, 116, 4) as u32,
        reloc_head: take(b, 120, 4) as u32,
        reloc_tail: take(b, 124, 4) as u32,
        reloc_count: take(b, 128, 8),
        comdat: b[136] != 0,
    }
}

fn hash_name(name: &[u8]) -> usize {
    let mut h: u64 = 14695981039346656037;
    let mut i = 0;
    while i < name.len() {
        h ^= name[i] as u64;
        h = h.wrapping_mul(1099511628211);
        i += 1;
    }
    (h as usize) & (BUCKETS - 1)
}

fn window(e: cap_common::window::error::Error) -> Fault {
    Fault::bare(
        e.code().as_bytes(),
        &[b"section contents could not be stored"],
    )
}

pub struct Sections {
    store: Store,
    name_bytes: Bytes,
    bytes_pool: Option<Bytes>,
    chunks: Option<Store>,
    reloc_pool: Option<Store>,
    buckets: [u32; BUCKETS],
    pub count: usize,
    pub current: Option<usize>,
    pub stack: [usize; 16],
    pub depth: usize,
    pub previous: Option<usize>,
}

impl Sections {
    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Result<Sections, Fault> {
        let store = match Store::new(system, directory, SECTION_WIDTH, pages) {
            Ok(s) => s,
            Err(e) => return Err(window(e)),
        };
        let name_bytes = match Bytes::new(system, directory, pages) {
            Ok(b) => b,
            Err(e) => {
                let mut s = store;
                s.finish(system);
                return Err(window(e));
            }
        };
        Ok(Sections {
            store,
            name_bytes,
            bytes_pool: None,
            chunks: None,
            reloc_pool: None,
            buckets: [NONE; BUCKETS],
            count: 0,
            current: None,
            stack: [0; 16],
            depth: 0,
            previous: None,
        })
    }

    pub fn get(&mut self, system: &mut System, i: usize) -> Result<Section, Fault> {
        let mut b = [0u8; SECTION_WIDTH];
        if let Err(e) = self.store.get(system, i as u64, &mut b) {
            return Err(window(e));
        }
        Ok(decode_section(&b))
    }

    pub fn set(&mut self, system: &mut System, i: usize, s: &Section) -> Result<(), Fault> {
        let mut b = [0u8; SECTION_WIDTH];
        encode_section(s, &mut b);
        if let Err(e) = self.store.set(system, i as u64, &b) {
            return Err(window(e));
        }
        Ok(())
    }

    pub fn name(
        &mut self,
        system: &mut System,
        s: &Section,
        out: &mut [u8; SECTION_NAME],
    ) -> Result<usize, Fault> {
        let len = if s.name_length > SECTION_NAME {
            SECTION_NAME
        } else {
            s.name_length
        };
        if len == 0 {
            return Ok(0);
        }
        match self.name_bytes.copy(system, s.name_off, &mut out[..len]) {
            Ok(n) => Ok(n),
            Err(e) => Err(window(e)),
        }
    }

    pub fn find(&mut self, system: &mut System, name: &[u8]) -> Result<Option<usize>, Fault> {
        let bucket = hash_name(name);
        let mut at = self.buckets[bucket];
        let mut buf = [0u8; SECTION_NAME];
        while at != NONE {
            let s = self.get(system, at as usize)?;
            if s.name_length == name.len() {
                let n = self.name(system, &s, &mut buf)?;
                if &buf[..n] == name {
                    return Ok(Some(at as usize));
                }
            }
            at = s.next_bucket;
        }
        Ok(None)
    }

    pub fn add(
        &mut self,
        system: &mut System,
        name: &[u8],
        flags: Flags,
        kind: SectionType,
    ) -> Result<usize, Fault> {
        if let Some(i) = self.find(system, name)? {
            return Ok(i);
        }
        if name.len() > SECTION_NAME {
            return Err(Fault::bare(b"R010", &[b"a section name is too long"]));
        }
        let name_off = self.name_bytes.length();
        if let Err(e) = self.name_bytes.add(system, name) {
            return Err(window(e));
        }
        let idx = self.count;
        let bucket = hash_name(name);
        let mut s = blank();
        s.name_off = name_off;
        s.name_length = name.len();
        s.flags = flags;
        s.kind = kind;
        s.parent = idx;
        s.sub = 0;
        s.next_bucket = self.buckets[bucket];
        s.next_child = NONE;
        let mut b = [0u8; SECTION_WIDTH];
        encode_section(&s, &mut b);
        if let Err(e) = self.store.add(system, &b) {
            return Err(window(e));
        }
        self.buckets[bucket] = idx as u32;
        self.count += 1;
        Ok(idx)
    }

    pub fn subsection(&mut self, system: &mut System, i: usize, n: i64) -> Result<usize, Fault> {
        let cur = self.get(system, i)?;
        let parent = cur.parent;
        if n == 0 {
            return Ok(parent);
        }
        let p = self.get(system, parent)?;
        let mut at = p.next_child;
        while at != NONE {
            let e = self.get(system, at as usize)?;
            if e.sub == n {
                return Ok(at as usize);
            }
            at = e.next_child;
        }
        let c = self.count;
        let mut s = blank();
        s.name_off = p.name_off;
        s.name_length = p.name_length;
        s.flags = p.flags;
        s.kind = p.kind;
        s.parent = parent;
        s.sub = n;
        s.next_child = p.next_child;
        let mut b = [0u8; SECTION_WIDTH];
        encode_section(&s, &mut b);
        if let Err(e) = self.store.add(system, &b) {
            return Err(window(e));
        }
        let mut p_upd = p;
        p_upd.next_child = c as u32;
        self.set(system, parent, &p_upd)?;
        self.count += 1;
        Ok(c)
    }

    pub fn here(&mut self, system: &mut System, i: usize) -> Result<(usize, u64), Fault> {
        let s = self.get(system, i)?;
        Ok((s.parent, s.base + s.offset))
    }

    pub fn start(&mut self, system: &mut System) -> Result<(), Fault> {
        let mut i = 0;
        while i < self.count {
            let mut s = self.get(system, i)?;
            s.offset = 0;
            self.set(system, i, &s)?;
            i += 1;
        }
        self.current = None;
        self.depth = 0;
        self.previous = None;
        Ok(())
    }

    pub fn end(&mut self, system: &mut System) -> Result<bool, Fault> {
        let mut i = 0;
        while i < self.count {
            let mut s = self.get(system, i)?;
            s.size = s.offset;
            self.set(system, i, &s)?;
            i += 1;
        }
        let mut moved = false;
        i = 0;
        while i < self.count {
            let mut p = self.get(system, i)?;
            if p.parent == i {
                if p.next_child == NONE {
                    if p.base != 0 {
                        moved = true;
                        p.base = 0;
                    }
                    p.total = p.size;
                    self.set(system, i, &p)?;
                } else {
                    let mut cursor = 0u64;
                    let mut last = i64::MIN;
                    loop {
                        let mut next: Option<(usize, i64, u64, u64)> = None;
                        let mut k = i as u32;
                        while k != NONE {
                            let e = self.get(system, k as usize)?;
                            if e.sub > last {
                                let better = match next {
                                    Some((_, nsub, _, _)) => e.sub < nsub,
                                    None => true,
                                };
                                if better {
                                    next = Some((k as usize, e.sub, e.base, e.size));
                                }
                            }
                            k = e.next_child;
                        }
                        let (n, nsub, nbase, nsize) = match next {
                            Some(x) => x,
                            None => break,
                        };
                        let base = cursor;
                        if nbase != base {
                            moved = true;
                            let mut en = self.get(system, n)?;
                            en.base = base;
                            self.set(system, n, &en)?;
                        }
                        cursor = base + nsize;
                        last = nsub;
                    }
                    let mut p_fin = self.get(system, i)?;
                    p_fin.total = cursor;
                    self.set(system, i, &p_fin)?;
                }
            }
            i += 1;
        }
        Ok(moved)
    }

    pub fn switch(&mut self, to: usize) {
        if self.current != Some(to) {
            self.previous = self.current;
        }
        self.current = Some(to);
    }

    pub fn open(&mut self, system: &mut System, directory: &[u8], pages: u32) -> Result<(), Fault> {
        if self.bytes_pool.is_none() {
            match Bytes::new(system, directory, pages) {
                Ok(b) => self.bytes_pool = Some(b),
                Err(e) => return Err(window(e)),
            }
        }
        if self.chunks.is_none() {
            match Store::new(system, directory, CHUNK_WIDTH, pages) {
                Ok(c) => self.chunks = Some(c),
                Err(e) => return Err(window(e)),
            }
        }
        if self.reloc_pool.is_none() {
            match Store::new(system, directory, RELOCATION_WIDTH, pages) {
                Ok(r) => self.reloc_pool = Some(r),
                Err(e) => return Err(window(e)),
            }
        }
        Ok(())
    }

    pub fn finish(&mut self, system: &mut System) {
        self.store.finish(system);
        self.name_bytes.finish(system);
        if let Some(b) = &mut self.bytes_pool {
            b.finish(system);
        }
        self.bytes_pool = None;
        if let Some(c) = &mut self.chunks {
            c.finish(system);
        }
        self.chunks = None;
        if let Some(r) = &mut self.reloc_pool {
            r.finish(system);
        }
        self.reloc_pool = None;
    }

    pub fn write(&mut self, system: &mut System, i: usize, data: &[u8]) -> Result<(), Fault> {
        if data.is_empty() {
            return Ok(());
        }
        let off = match &mut self.bytes_pool {
            Some(pool) => {
                let o = pool.length();
                if let Err(e) = pool.add(system, data) {
                    return Err(window(e));
                }
                o
            }
            None => return Ok(()),
        };
        let mut s = self.get(system, i)?;
        let len = data.len() as u64;
        if let Some(chunks) = &mut self.chunks {
            if s.chunk_tail != NONE {
                let mut cb = [0u8; CHUNK_WIDTH];
                if let Err(e) = chunks.get(system, s.chunk_tail as u64, &mut cb) {
                    return Err(window(e));
                }
                let prev_off = take(&cb, 8, 8);
                let prev_len = take(&cb, 16, 8);
                if prev_off + prev_len == off {
                    put(&mut cb, 16, 8, prev_len + len);
                    if let Err(e) = chunks.set(system, s.chunk_tail as u64, &cb) {
                        return Err(window(e));
                    }
                    return Ok(());
                }
                let new_id = chunks.length() as u32;
                put(&mut cb, 0, 4, new_id as u64);
                if let Err(e) = chunks.set(system, s.chunk_tail as u64, &cb) {
                    return Err(window(e));
                }
                let mut nb = [0u8; CHUNK_WIDTH];
                put(&mut nb, 0, 4, NONE as u64);
                put(&mut nb, 8, 8, off);
                put(&mut nb, 16, 8, len);
                if let Err(e) = chunks.add(system, &nb) {
                    return Err(window(e));
                }
                s.chunk_tail = new_id;
                self.set(system, i, &s)?;
            } else {
                let new_id = chunks.length() as u32;
                let mut nb = [0u8; CHUNK_WIDTH];
                put(&mut nb, 0, 4, NONE as u64);
                put(&mut nb, 8, 8, off);
                put(&mut nb, 16, 8, len);
                if let Err(e) = chunks.add(system, &nb) {
                    return Err(window(e));
                }
                s.chunk_head = new_id;
                s.chunk_tail = new_id;
                self.set(system, i, &s)?;
            }
        }
        Ok(())
    }

    pub fn chunk(&mut self, system: &mut System, id: u32) -> Result<(u32, u64, u64), Fault> {
        let mut cb = [0u8; CHUNK_WIDTH];
        if let Some(chunks) = &mut self.chunks
            && let Err(e) = chunks.get(system, id as u64, &mut cb)
        {
            return Err(window(e));
        }
        Ok((take(&cb, 0, 4) as u32, take(&cb, 8, 8), take(&cb, 16, 8)))
    }

    pub fn copy_bytes(
        &mut self,
        system: &mut System,
        at: u64,
        out: &mut [u8],
    ) -> Result<usize, Fault> {
        match &mut self.bytes_pool {
            Some(pool) => match pool.copy(system, at, out) {
                Ok(n) => Ok(n),
                Err(e) => Err(window(e)),
            },
            None => Ok(0),
        }
    }

    pub fn relocate(&mut self, system: &mut System, i: usize, r: &Recorded) -> Result<(), Fault> {
        let mut s = self.get(system, i)?;
        if let Some(store) = &mut self.reloc_pool {
            let new_id = store.length() as u32;
            let mut b = [0u8; RELOCATION_WIDTH];
            put(&mut b, 0, 8, r.offset);
            put(&mut b, 8, 4, r.target as u64);
            b[12] = r.section as u8;
            put(&mut b, 16, 4, r.kind.number() as u64);
            put(&mut b, 24, 8, r.addend as u64);
            put(&mut b, 32, 4, NONE as u64);
            if let Err(e) = store.add(system, &b) {
                return Err(window(e));
            }
            if s.reloc_tail != NONE {
                let mut tb = [0u8; RELOCATION_WIDTH];
                if let Err(e) = store.get(system, s.reloc_tail as u64, &mut tb) {
                    return Err(window(e));
                }
                put(&mut tb, 32, 4, new_id as u64);
                if let Err(e) = store.set(system, s.reloc_tail as u64, &tb) {
                    return Err(window(e));
                }
            } else {
                s.reloc_head = new_id;
            }
            s.reloc_tail = new_id;
            s.reloc_count += 1;
            self.set(system, i, &s)?;
        }
        Ok(())
    }

    pub fn relocation_next(
        &mut self,
        system: &mut System,
        id: u32,
    ) -> Result<(Recorded, u32), Fault> {
        let mut b = [0u8; RELOCATION_WIDTH];
        if let Some(store) = &mut self.reloc_pool
            && let Err(e) = store.get(system, id as u64, &mut b)
        {
            return Err(window(e));
        }
        let rec = Recorded {
            offset: take(&b, 0, 8),
            target: take(&b, 8, 4) as u32,
            section: b[12] != 0,
            kind: RelocationType::from_number(take(&b, 16, 4) as u32),
            addend: take(&b, 24, 8) as i64,
        };
        let next = take(&b, 32, 4) as u32;
        Ok((rec, next))
    }
}
