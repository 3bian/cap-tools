// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::facts::Facts;
use crate::problem::Problem;

use super::{INDEXES, Index};

pub struct Indexes {
    slots: [Option<Index>; INDEXES],
    pub read: u64,
}

impl Indexes {
    pub fn clear(&mut self, system: &mut System) {
        let mut i = 0;
        while i < INDEXES {
            if let Some(x) = &mut self.slots[i] {
                x.finish(system);
            }
            self.slots[i] = None;
            i += 1;
        }
    }

    pub fn get(
        &mut self,
        system: &mut System,
        facts: &mut Facts,
        table: usize,
        width: usize,
    ) -> Result<Option<usize>, Problem> {
        let mut free = INDEXES;
        let mut i = 0;
        while i < INDEXES {
            match &mut self.slots[i] {
                Some(x) if x.table == table && x.width == width => {
                    if x.current(facts) {
                        return Ok(Some(i));
                    }
                    x.finish(system);
                    self.slots[i] = None;
                    free = i;
                }
                None if free == INDEXES => free = i,
                _ => {}
            }
            i += 1;
        }
        if free == INDEXES {
            return Ok(None);
        }
        let x = Index::build(system, facts, table, width, &mut self.read)?;
        self.slots[free] = Some(x);
        Ok(Some(free))
    }

    pub fn index(&mut self, slot: usize) -> Option<&mut Index> {
        match &mut self.slots[slot] {
            Some(x) => Some(x),
            None => None,
        }
    }

    pub fn new() -> Indexes {
        Indexes {
            slots: [None, None, None, None, None, None, None, None],
            read: 0,
        }
    }
}
