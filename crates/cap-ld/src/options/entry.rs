// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_elf::field::Field;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub kind: u8,
    pub name: u64,
    pub name_length: u32,
    pub value: u64,
    pub text: u64,
    pub text_length: u32,
    pub numeric: bool,
}

impl Entry {
    pub fn read(b: &[u8]) -> Entry {
        Entry {
            kind: b[0],
            name: Field::get(b, 1, 8),
            name_length: Field::get(b, 9, 4) as u32,
            value: Field::get(b, 13, 8),
            text: Field::get(b, 21, 8),
            text_length: Field::get(b, 29, 4) as u32,
            numeric: b[33] != 0,
        }
    }

    pub fn write(&self, b: &mut [u8]) {
        b[0] = self.kind;
        Field::set(b, 1, 8, self.name);
        Field::set(b, 9, 4, self.name_length as u64);
        Field::set(b, 13, 8, self.value);
        Field::set(b, 21, 8, self.text);
        Field::set(b, 29, 4, self.text_length as u64);
        b[33] = self.numeric as u8;
    }
}
