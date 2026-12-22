// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::column::{Column, NAME};
use super::kind::Kind;

pub const COLUMNS: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Relation {
    pub name: [u8; NAME],
    pub name_length: usize,
    pub columns: [Column; COLUMNS],
    pub count: usize,
    pub keys: [u8; COLUMNS],
    pub key_count: usize,
}

impl Relation {
    pub fn new(name: &[u8]) -> Option<Relation> {
        if name.len() > NAME {
            return None;
        }
        let mut r = Relation {
            name: [0; NAME],
            name_length: name.len(),
            columns: [Column {
                name: [0; NAME],
                name_length: 0,
                kind: Kind::U64,
            }; COLUMNS],
            count: 0,
            keys: [0; COLUMNS],
            key_count: 0,
        };
        r.name[..name.len()].copy_from_slice(name);
        Some(r)
    }

    pub fn name(&self) -> &[u8] {
        &self.name[..self.name_length]
    }

    pub fn add(&mut self, column: Column) -> bool {
        if self.count == COLUMNS || self.find(column.name()).is_some() {
            return false;
        }
        self.columns[self.count] = column;
        self.count += 1;
        true
    }

    pub fn find(&self, name: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.count {
            if self.columns[i].name() == name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn key(&mut self, name: &[u8]) -> bool {
        match self.find(name) {
            Some(i) if self.key_count < COLUMNS => {
                self.keys[self.key_count] = i as u8;
                self.key_count += 1;
                true
            }
            _ => false,
        }
    }
}
