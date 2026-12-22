// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::text::bytes::Bytes;
use cap_common::window::store::Store;
use cap_common_elf::flags::Flags;
use cap_common_elf::relocation_type::RelocationType;
use cap_common_elf::section_type::SectionType;

use crate::fault::Fault;

pub const SECTIONS: usize = 1024;
pub const SECTION_NAME: usize = 256;
const RELOCATION: usize = 32;

#[derive(Clone, Copy)]
pub struct Recorded {
    pub offset: u64,
    pub target: u32,
    pub section: bool,
    pub kind: RelocationType,
    pub addend: i64,
}

pub struct Section {
    pub name: [u8; SECTION_NAME],
    pub name_length: usize,
    pub flags: Flags,
    pub kind: SectionType,
    pub align: u64,
    pub offset: u64,
    pub size: u64,
    pub bytes: Option<Bytes>,
    pub relocations: Option<Store>,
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
}

pub const NO_GROUP: u32 = u32::MAX;

impl Section {
    pub fn name(&self) -> &[u8] {
        &self.name[..self.name_length]
    }

    pub fn relocation_count(&self) -> u64 {
        match &self.relocations {
            Some(s) => s.length(),
            None => 0,
        }
    }
}

const BLANK: Section = Section {
    name: [0; SECTION_NAME],
    name_length: 0,
    flags: Flags { bits: 0 },
    kind: SectionType::Progbits,
    align: 1,
    offset: 0,
    size: 0,
    bytes: None,
    relocations: None,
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
};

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

fn window(e: cap_common::window::error::Error) -> Fault {
    Fault::bare(
        e.code().as_bytes(),
        &[b"section contents could not be stored"],
    )
}

pub struct Sections {
    pub list: [Section; SECTIONS],
    pub count: usize,
    pub current: Option<usize>,
    pub stack: [usize; 16],
    pub depth: usize,
    pub previous: Option<usize>,
}

impl Sections {
    pub fn new() -> Sections {
        Sections {
            list: [BLANK; SECTIONS],
            count: 0,
            current: None,
            stack: [0; 16],
            depth: 0,
            previous: None,
        }
    }

    pub fn find(&self, name: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.count {
            if self.list[i].parent == i && self.list[i].name() == name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn add(&mut self, name: &[u8], flags: Flags, kind: SectionType) -> Result<usize, Fault> {
        if let Some(i) = self.find(name) {
            return Ok(i);
        }
        if self.count == SECTIONS || name.len() > SECTION_NAME {
            return Err(Fault::bare(
                b"R010",
                &[b"too many sections, or a section name too long"],
            ));
        }
        let s = &mut self.list[self.count];
        s.name[..name.len()].copy_from_slice(name);
        s.name_length = name.len();
        s.flags = flags;
        s.kind = kind;
        s.parent = self.count;
        s.sub = 0;
        self.count += 1;
        Ok(self.count - 1)
    }

    pub fn subsection(&mut self, i: usize, n: i64) -> Result<usize, Fault> {
        let parent = self.list[i].parent;
        if n == 0 {
            return Ok(parent);
        }
        let mut k = 0;
        while k < self.count {
            if self.list[k].parent == parent && self.list[k].sub == n {
                return Ok(k);
            }
            k += 1;
        }
        if self.count == SECTIONS {
            return Err(Fault::bare(
                b"R010",
                &[b"too many sections and subsections"],
            ));
        }
        let c = self.count;
        let name = self.list[parent].name;
        let length = self.list[parent].name_length;
        let flags = self.list[parent].flags;
        let kind = self.list[parent].kind;
        let s = &mut self.list[c];
        s.name = name;
        s.name_length = length;
        s.flags = flags;
        s.kind = kind;
        s.parent = parent;
        s.sub = n;
        self.count += 1;
        Ok(c)
    }

    pub fn here(&self, i: usize) -> (usize, u64) {
        (self.list[i].parent, self.list[i].base + self.list[i].offset)
    }

    pub fn start(&mut self) {
        let mut i = 0;
        while i < self.count {
            self.list[i].offset = 0;
            i += 1;
        }
        self.current = None;
        self.depth = 0;
        self.previous = None;
    }

    pub fn end(&mut self) -> bool {
        let mut i = 0;
        while i < self.count {
            self.list[i].size = self.list[i].offset;
            i += 1;
        }
        let mut moved = false;
        i = 0;
        while i < self.count {
            if self.list[i].parent == i {
                let mut cursor = 0u64;
                let mut last = i64::MIN;
                loop {
                    let mut next: Option<usize> = None;
                    let mut k = 0;
                    while k < self.count {
                        let e = &self.list[k];
                        if e.parent == i && e.sub > last {
                            let better = match next {
                                Some(n) => e.sub < self.list[n].sub,
                                None => true,
                            };
                            if better {
                                next = Some(k);
                            }
                        }
                        k += 1;
                    }
                    let n = match next {
                        Some(n) => n,
                        None => break,
                    };
                    let base = cursor;
                    if self.list[n].base != base {
                        moved = true;
                    }
                    self.list[n].base = base;
                    cursor = base + self.list[n].size;
                    last = self.list[n].sub;
                }
                self.list[i].total = cursor;
            }
            i += 1;
        }
        moved
    }

    pub fn switch(&mut self, to: usize) {
        if self.current != Some(to) {
            self.previous = self.current;
        }
        self.current = Some(to);
    }

    pub fn open(&mut self, system: &mut System, directory: &[u8], pages: u32) -> Result<(), Fault> {
        let mut i = 0;
        while i < self.count {
            let s = &mut self.list[i];
            if s.bytes.is_none() {
                match Bytes::new(system, directory, pages) {
                    Ok(b) => s.bytes = Some(b),
                    Err(e) => return Err(window(e)),
                }
            }
            if s.relocations.is_none() {
                match Store::new(system, directory, RELOCATION, pages) {
                    Ok(r) => s.relocations = Some(r),
                    Err(e) => return Err(window(e)),
                }
            }
            i += 1;
        }
        Ok(())
    }

    pub fn finish(&mut self, system: &mut System) {
        let mut i = 0;
        while i < self.count {
            if let Some(b) = &mut self.list[i].bytes {
                b.finish(system);
            }
            self.list[i].bytes = None;
            if let Some(r) = &mut self.list[i].relocations {
                r.finish(system);
            }
            self.list[i].relocations = None;
            i += 1;
        }
    }

    pub fn write(&mut self, system: &mut System, i: usize, data: &[u8]) -> Result<(), Fault> {
        if let Some(b) = &mut self.list[i].bytes
            && let Err(e) = b.add(system, data)
        {
            return Err(window(e));
        }
        Ok(())
    }

    pub fn relocate(&mut self, system: &mut System, i: usize, r: &Recorded) -> Result<(), Fault> {
        if let Some(store) = &mut self.list[i].relocations {
            let mut b = [0u8; RELOCATION];
            put(&mut b, 0, 8, r.offset);
            put(&mut b, 8, 4, r.target as u64);
            b[12] = r.section as u8;
            put(&mut b, 16, 4, r.kind.number() as u64);
            put(&mut b, 24, 8, r.addend as u64);
            if let Err(e) = store.add(system, &b) {
                return Err(window(e));
            }
        }
        Ok(())
    }

    pub fn relocation(&mut self, system: &mut System, i: usize, n: u64) -> Result<Recorded, Fault> {
        let mut b = [0u8; RELOCATION];
        if let Some(store) = &mut self.list[i].relocations
            && let Err(e) = store.get(system, n, &mut b)
        {
            return Err(window(e));
        }
        Ok(Recorded {
            offset: take(&b, 0, 8),
            target: take(&b, 8, 4) as u32,
            section: b[12] != 0,
            kind: RelocationType::from_number(take(&b, 16, 4) as u32),
            addend: take(&b, 24, 8) as i64,
        })
    }
}
