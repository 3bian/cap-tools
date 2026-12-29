// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::bin_stream::BinStream;
use cap_common::text::field::Field;

pub const PREFIX: usize = 24;
pub const SIZE: usize = 56;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SymbolRecord {
    pub index: u32,
    pub letter: u8,
    pub name_len: u32,
    pub name_offset: u32,
    pub size: u64,
    pub undefined: bool,
    pub value: u64,
}

impl SymbolRecord {
    pub fn decode(bytes: &[u8; SIZE]) -> SymbolRecord {
        let mut s = BinStream::new(bytes);
        let value = s.u64_le().unwrap_or(0);
        let size = s.u64_le().unwrap_or(0);
        let name_offset = s.u32_le().unwrap_or(0);
        let name_len = s.u32_le().unwrap_or(0);
        let index = s.u32_le().unwrap_or(0);
        let letter = s.u8().unwrap_or(0);
        let undefined = s.u8().unwrap_or(0) != 0;
        SymbolRecord {
            index,
            letter,
            name_len,
            name_offset,
            size,
            undefined,
            value,
        }
    }

    pub fn encode(&self, prefix: &[u8], out: &mut [u8; SIZE]) {
        let mut r = [0u8; SIZE];
        Field::set(&mut r, 0, 8, self.value);
        Field::set(&mut r, 8, 8, self.size);
        Field::set(&mut r, 16, 4, self.name_offset as u64);
        Field::set(&mut r, 20, 4, self.name_len as u64);
        Field::set(&mut r, 24, 4, self.index as u64);
        r[28] = self.letter;
        r[29] = self.undefined as u8;
        let p = if prefix.len() < PREFIX {
            prefix.len()
        } else {
            PREFIX
        };
        r[SIZE - PREFIX..SIZE - PREFIX + p].copy_from_slice(&prefix[..p]);
        *out = r;
    }

    pub fn new(
        value: u64,
        size: u64,
        name_offset: u32,
        name_len: u32,
        index: u32,
        letter: u8,
        undefined: bool,
    ) -> SymbolRecord {
        SymbolRecord {
            index,
            letter,
            name_len,
            name_offset,
            size,
            undefined,
            value,
        }
    }
}
