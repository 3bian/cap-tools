// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::ebnf::{Grammar, NONE, Shape};

pub struct Items {
    pub targets: [u32; 512],
    pub tops: [u32; 512],
    pub subs: [u32; 512],
    pub count: usize,
    pub overflow: bool,
}

impl Items {
    pub fn gather(&mut self, g: &Grammar, rule: usize) {
        let root = g.rules[rule].root;
        let mut top = 1;
        if g.parts[root as usize].shape == Shape::Choice {
            let mut alt = g.parts[root as usize].first;
            while alt != NONE {
                self.add(alt, top, 0);
                let mut sub = 0;
                self.nested(g, alt, top, &mut sub);
                alt = g.parts[alt as usize].next;
                top += 1;
            }
        } else {
            self.add(root, 1, 0);
            let mut sub = 0;
            self.nested(g, root, 1, &mut sub);
        }
    }

    pub fn new() -> Items {
        Items {
            targets: [NONE; 512],
            tops: [0; 512],
            subs: [0; 512],
            count: 0,
            overflow: false,
        }
    }

    pub(super) fn add(&mut self, target: u32, top: u32, sub: u32) {
        if self.count == 512 {
            self.overflow = true;
            return;
        }
        self.targets[self.count] = target;
        self.tops[self.count] = top;
        self.subs[self.count] = sub;
        self.count += 1;
    }

    pub(super) fn nested(&mut self, g: &Grammar, p: u32, top: u32, sub: &mut u32) {
        let part = g.parts[p as usize];
        match part.shape {
            Shape::Terminal | Shape::Name => {}
            Shape::Choice => {
                let mut c = part.first;
                while c != NONE {
                    *sub += 1;
                    self.add(c, top, *sub);
                    self.nested(g, c, top, sub);
                    c = g.parts[c as usize].next;
                }
            }
            Shape::Optional | Shape::Repeat => {
                *sub += 1;
                self.add(part.first, top, *sub);
                self.nested(g, part.first, top, sub);
            }
            Shape::Sequence => {
                let mut c = part.first;
                while c != NONE {
                    self.nested(g, c, top, sub);
                    c = g.parts[c as usize].next;
                }
            }
            Shape::Except => self.nested(g, part.first, top, sub),
        }
    }
}
