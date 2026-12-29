// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::field::Field;

use super::RECORD;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Record {
    pub kind: u8,
    pub negative: bool,
    pub children: u32,
    pub size: u32,
    pub text: u64,
    pub text_length: u32,
    pub value: u64,
}

impl Record {
    pub(super) fn read(b: &[u8; RECORD]) -> Record {
        Record {
            kind: b[0],
            negative: b[1] != 0,
            children: Field::get32(b, 4),
            size: Field::get32(b, 8),
            text_length: Field::get32(b, 12),
            text: Field::get64(b, 16),
            value: Field::get64(b, 24),
        }
    }

    pub(super) fn write(&self, b: &mut [u8; RECORD]) {
        b[0] = self.kind;
        b[1] = self.negative as u8;
        b[4..8].copy_from_slice(&self.children.to_le_bytes());
        b[8..12].copy_from_slice(&self.size.to_le_bytes());
        b[12..16].copy_from_slice(&self.text_length.to_le_bytes());
        b[16..24].copy_from_slice(&self.text.to_le_bytes());
        b[24..32].copy_from_slice(&self.value.to_le_bytes());
    }
}
