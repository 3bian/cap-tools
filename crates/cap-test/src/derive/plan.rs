// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::ebnf::{Grammar, NONE, PARTS, Shape};

pub struct Plan {
    pub marks: [bool; PARTS],
    pub drop: u32,
}

impl Plan {
    pub fn mark(&mut self, g: &Grammar, p: u32, target: u32) -> bool {
        if p == target {
            self.marks[p as usize] = true;
            return true;
        }
        let part = g.parts[p as usize];
        if part.shape == Shape::Terminal || part.shape == Shape::Name {
            return false;
        }
        let mut c = part.first;
        while c != NONE {
            if self.mark(g, c, target) {
                self.marks[p as usize] = true;
                return true;
            }
            if part.shape == Shape::Except {
                return false;
            }
            c = g.parts[c as usize].next;
        }
        false
    }

    pub fn new() -> Plan {
        Plan {
            marks: [false; PARTS],
            drop: NONE,
        }
    }
}
