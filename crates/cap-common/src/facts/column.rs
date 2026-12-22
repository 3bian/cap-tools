// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::kind::Kind;

pub const NAME: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Column {
    pub name: [u8; NAME],
    pub name_length: usize,
    pub kind: Kind,
}

impl Column {
    pub fn new(name: &[u8], kind: Kind) -> Option<Column> {
        if name.len() > NAME {
            return None;
        }
        let mut c = Column {
            name: [0; NAME],
            name_length: name.len(),
            kind,
        };
        c.name[..name.len()].copy_from_slice(name);
        Some(c)
    }

    pub fn name(&self) -> &[u8] {
        &self.name[..self.name_length]
    }
}
