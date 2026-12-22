// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::relation::Relation;

pub const RELATIONS: usize = 64;
pub const TABLE: &[u8] = include_bytes!("../../../../tables/relations.lisp");

pub struct Relations {
    relations: [Option<Relation>; RELATIONS],
    count: usize,
}

impl Relations {
    pub fn new() -> Relations {
        Relations {
            relations: [None; RELATIONS],
            count: 0,
        }
    }

    pub fn length(&self) -> usize {
        self.count
    }

    pub fn get(&self, index: usize) -> Option<Relation> {
        if index < self.count {
            return self.relations[index];
        }
        None
    }

    pub fn find(&self, name: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.count {
            if let Some(r) = &self.relations[i]
                && r.name() == name
            {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn add(&mut self, relation: Relation) -> bool {
        if let Some(i) = self.find(relation.name()) {
            return self.relations[i] == Some(relation);
        }
        if self.count == RELATIONS {
            return false;
        }
        self.relations[self.count] = Some(relation);
        self.count += 1;
        true
    }
}
