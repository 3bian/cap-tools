// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_elf::field::Field;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Relaxation {
    pub start: u64,
    pub part: u32,
    pub count: u32,
    pub before: u32,
    pub kind: u8,
}

impl Relaxation {
    pub fn new(part: u32, start: u64, count: u32, kind: u8) -> Relaxation {
        Relaxation {
            start,
            part,
            count,
            before: 0,
            kind,
        }
    }

    pub fn read(b: &[u8]) -> Relaxation {
        Relaxation {
            start: Field::get(b, 0, 8),
            part: Field::get(b, 8, 4) as u32,
            count: Field::get(b, 12, 4) as u32,
            before: Field::get(b, 16, 4) as u32,
            kind: b[20],
        }
    }

    pub fn write(&self, b: &mut [u8]) {
        Field::set(b, 0, 8, self.start);
        Field::set(b, 8, 4, self.part as u64);
        Field::set(b, 12, 4, self.count as u64);
        Field::set(b, 16, 4, self.before as u64);
        b[20] = self.kind;
        b[21] = 0;
        b[22] = 0;
        b[23] = 0;
    }
}
