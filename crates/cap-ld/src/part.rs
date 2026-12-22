// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_elf::field::Field;

pub const PART: usize = 80;

pub const LIVE: u8 = 1;
pub const SPECIAL: u8 = 2;
pub const DISCARDED: u8 = 4;

pub const NOT_SYNTHETIC: u8 = 0;
pub const COMMONS: u8 = 1;
pub const RESOLVER: u8 = 2;
pub const COMPARTMENT_HEADER: u8 = 3;
pub const SWITCHER_SLOT: u8 = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Part {
    pub object: u32,
    pub kind: u32,
    pub flags: u64,
    pub size: u64,
    pub align: u64,
    pub offset: u64,
    pub output: u32,
    pub rela: u32,
    pub at: u64,
    pub next: u32,
    pub state: u8,
    pub synthetic: u8,
    pub name: u32,
    pub info: u32,
    pub link: u32,
    pub relocations: u32,
}

impl Part {
    pub fn new(object: u32) -> Part {
        Part {
            object,
            kind: 0,
            flags: 0,
            size: 0,
            align: 1,
            offset: 0,
            output: u32::MAX,
            rela: 0,
            at: 0,
            next: u32::MAX,
            state: 0,
            synthetic: NOT_SYNTHETIC,
            name: 0,
            info: 0,
            link: 0,
            relocations: 0,
        }
    }

    pub fn read(b: &[u8]) -> Part {
        Part {
            object: Field::get(b, 0, 4) as u32,
            kind: Field::get(b, 4, 4) as u32,
            flags: Field::get(b, 8, 8),
            size: Field::get(b, 16, 8),
            align: Field::get(b, 24, 8),
            offset: Field::get(b, 32, 8),
            output: Field::get(b, 40, 4) as u32,
            rela: Field::get(b, 44, 4) as u32,
            at: Field::get(b, 48, 8),
            next: Field::get(b, 56, 4) as u32,
            state: b[60],
            synthetic: b[61],
            name: Field::get(b, 64, 4) as u32,
            info: Field::get(b, 68, 4) as u32,
            link: Field::get(b, 72, 4) as u32,
            relocations: Field::get(b, 76, 4) as u32,
        }
    }

    pub fn write(&self, b: &mut [u8]) {
        Field::set(b, 0, 4, self.object as u64);
        Field::set(b, 4, 4, self.kind as u64);
        Field::set(b, 8, 8, self.flags);
        Field::set(b, 16, 8, self.size);
        Field::set(b, 24, 8, self.align);
        Field::set(b, 32, 8, self.offset);
        Field::set(b, 40, 4, self.output as u64);
        Field::set(b, 44, 4, self.rela as u64);
        Field::set(b, 48, 8, self.at);
        Field::set(b, 56, 4, self.next as u64);
        b[60] = self.state;
        b[61] = self.synthetic;
        b[62] = 0;
        b[63] = 0;
        Field::set(b, 64, 4, self.name as u64);
        Field::set(b, 68, 4, self.info as u64);
        Field::set(b, 72, 4, self.link as u64);
        Field::set(b, 76, 4, self.relocations as u64);
    }

    pub fn special(&self) -> bool {
        self.state & SPECIAL != 0
    }

    pub fn live(&self) -> bool {
        self.state & LIVE != 0
    }
}
