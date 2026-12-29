// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const RECORD: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Record {
    pub base: u8,
    pub fired: u32,
    pub a: u64,
    pub call: u64,
    pub link: u32,
}

impl Record {
    pub(crate) fn read(b: &[u8; RECORD]) -> Record {
        let mut f = [0u8; 4];
        f.copy_from_slice(&b[4..8]);
        let mut a = [0u8; 8];
        a.copy_from_slice(&b[8..16]);
        let mut c = [0u8; 8];
        c.copy_from_slice(&b[16..24]);
        let mut l = [0u8; 4];
        l.copy_from_slice(&b[24..28]);
        Record {
            base: b[0],
            fired: u32::from_le_bytes(f),
            a: u64::from_le_bytes(a),
            call: u64::from_le_bytes(c),
            link: u32::from_le_bytes(l),
        }
    }

    pub(crate) fn write(&self, b: &mut [u8; RECORD]) {
        b[0] = self.base;
        b[4..8].copy_from_slice(&self.fired.to_le_bytes());
        b[8..16].copy_from_slice(&self.a.to_le_bytes());
        b[16..24].copy_from_slice(&self.call.to_le_bytes());
        b[24..28].copy_from_slice(&self.link.to_le_bytes());
    }
}
