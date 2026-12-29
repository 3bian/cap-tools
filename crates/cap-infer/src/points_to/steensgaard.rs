// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::field::Field;
use cap_common::window::arena::Arena;


/// Near-linear O(n alpha(n)) Steensgaard union-find prefilter backed by `Arena`.
pub struct Steensgaard {
    pub(super) parent: Option<Arena>,
    pub(super) rank: Option<Arena>,
    pub(super) count: u32,
}

impl Steensgaard {
    pub fn ensure(&mut self, id: u32) -> bool {
        while self.count <= id {
            let mut b = [0u8; 4];
            Field::put32(&mut b, 0, self.count);
            let ok_p = match &mut self.parent {
                Some(a) => a.push(&b).is_some(),
                None => false,
            };
            let ok_r = match &mut self.rank {
                Some(a) => a.push(&[0u8]).is_some(),
                None => false,
            };
            if !ok_p || !ok_r {
                return false;
            }
            self.count += 1;
        }
        true
    }

    pub fn find(&mut self, x: u32) -> u32 {
        if x >= self.count {
            return x;
        }
        let mut root = x;
        loop {
            let p = self.get_parent(root);
            if p == root {
                break;
            }
            root = p;
        }
        let mut cur = x;
        while cur != root {
            let next_p = self.get_parent(cur);
            self.set_parent(cur, root);
            cur = next_p;
        }
        root
    }

    pub fn finish(&mut self) {
        if let Some(a) = &mut self.parent {
            a.free();
        }
        self.parent = None;
        if let Some(a) = &mut self.rank {
            a.free();
        }
        self.rank = None;
        self.count = 0;
    }

    pub(super) fn get_parent(&self, x: u32) -> u32 {
        let a = match &self.parent {
            Some(a) => a,
            None => return x,
        };
        let mut b = [0u8; 4];
        if a.get(x as usize, &mut b) {
            Field::get32(&b, 0)
        } else {
            x
        }
    }

    pub(super) fn get_rank(&self, x: u32) -> u8 {
        let a = match &self.rank {
            Some(a) => a,
            None => return 0,
        };
        let mut b = [0u8; 1];
        if a.get(x as usize, &mut b) { b[0] } else { 0 }
    }

    pub fn new(initial_vars: usize) -> Option<Steensgaard> {
        let cap = if initial_vars < 64 { 64 } else { initial_vars };
        let parent = Arena::new(4, cap)?;
        let rank = match Arena::new(1, cap) {
            Some(r) => r,
            None => {
                let mut p = parent;
                p.free();
                return None;
            }
        };
        Some(Steensgaard {
            parent: Some(parent),
            rank: Some(rank),
            count: 0,
        })
    }

    pub fn same_class(&mut self, a: u32, b: u32) -> bool {
        if a >= self.count || b >= self.count {
            return false;
        }
        self.find(a) == self.find(b)
    }

    pub(super) fn set_parent(&self, x: u32, p: u32) {
        if let Some(a) = &self.parent {
            let mut b = [0u8; 4];
            Field::put32(&mut b, 0, p);
            let _ = a.set(x as usize, &b);
        }
    }

    pub(super) fn set_rank(&self, x: u32, r: u8) {
        if let Some(a) = &self.rank {
            let _ = a.set(x as usize, &[r]);
        }
    }

    pub fn union(&mut self, a: u32, b: u32) {
        if !self.ensure(a) || !self.ensure(b) {
            return;
        }
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb {
            return;
        }
        let rka = self.get_rank(ra);
        let rkb = self.get_rank(rb);
        if rka < rkb {
            self.set_parent(ra, rb);
        } else if rka > rkb {
            self.set_parent(rb, ra);
        } else {
            self.set_parent(rb, ra);
            self.set_rank(ra, rka.saturating_add(1));
        }
    }
}
