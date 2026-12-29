// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_elf::field::Field;
use super::{DESCRIPTOR, GENERAL, PROCEDURE};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    pub kind: u8,
    pub object: u32,
    pub index: u32,
    pub at: u32,
}

impl Slot {
    pub fn read(b: &[u8]) -> Slot {
        Slot {
            kind: b[0],
            object: Field::get(b, 4, 4) as u32,
            index: Field::get(b, 8, 4) as u32,
            at: Field::get(b, 12, 4) as u32,
        }
    }

    pub fn words(kind: u8) -> u32 {
        if kind == GENERAL || kind == DESCRIPTOR {
            2
        } else if kind == PROCEDURE {
            0
        } else {
            1
        }
    }

    pub fn write(&self, b: &mut [u8]) {
        b[0] = self.kind;
        b[1] = 0;
        b[2] = 0;
        b[3] = 0;
        Field::set(b, 4, 4, self.object as u64);
        Field::set(b, 8, 4, self.index as u64);
        Field::set(b, 12, 4, self.at as u64);
        Field::set(b, 16, 8, 0);
    }
}
