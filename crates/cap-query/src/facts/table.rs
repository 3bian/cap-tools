// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::column::Column;
use cap_common::facts::kind::Kind;

use crate::word::Word;

use super::{NONE, WIDTH};

#[derive(Clone, Copy)]
pub struct Table {
    pub name: Word,
    pub columns: [Column; WIDTH],
    pub count: usize,
    pub keys: usize,
    pub first: u64,
    pub last: u64,
    pub rows: u64,
    pub edits: u64,
    pub source: bool,
}

impl Table {
    pub fn add(&mut self, name: &[u8], kind: Kind) -> bool {
        if self.count == WIDTH || self.find(name).is_some() {
            return false;
        }
        match Column::new(name, kind) {
            Some(c) => {
                self.columns[self.count] = c;
                self.count += 1;
                true
            }
            None => false,
        }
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

    pub fn new(name: Word) -> Table {
        Table {
            name,
            columns: [Column {
                name: [0; 32],
                name_length: 0,
                kind: Kind::U64,
            }; WIDTH],
            count: 0,
            keys: 0,
            first: NONE,
            last: NONE,
            rows: 0,
            edits: 0,
            source: false,
        }
    }
}
