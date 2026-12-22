// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Member {
    pub data: u64,
    pub header: u64,
    name: [u8; Member::NAME],
    name_length: usize,
    pub next: u64,
    pub size: u64,
}

impl Member {
    pub const NAME: usize = 256;

    pub fn name(&self) -> &[u8] {
        &self.name[..self.name_length]
    }

    pub fn new(header: u64, size: u64) -> Member {
        let data = header + 60;
        Member {
            data,
            header,
            name: [0; Member::NAME],
            name_length: 0,
            next: data + size + (size & 1),
            size,
        }
    }

    pub fn set_name(&mut self, name: &[u8]) -> bool {
        if name.len() > Member::NAME {
            return false;
        }
        self.name[..name.len()].copy_from_slice(name);
        self.name_length = name.len();
        true
    }

    pub fn special(&self) -> bool {
        self.name() == b"/" || self.name() == b"//" || self.name() == b"/SYM64/"
    }
}
