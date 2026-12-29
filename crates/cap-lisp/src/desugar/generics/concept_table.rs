// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::field::Field;
use cap_common::window::arena::Arena;
use cap_common::window::arena::BytePool;

use super::CONSTRAINT_AND;
use super::CONSTRAINT_ATOMIC;
use super::CONSTRAINT_OR;
use super::CONSTRAINT_REC;
use super::NO_CONSTRAINT;

pub struct ConceptTable {
    pub(super) nodes: Option<Arena>,
    pub(super) names: Option<BytePool>,
}

impl ConceptTable {
    pub fn atomic(&mut self, predicate: &[u8]) -> u32 {
        let mut pool = match self.names {
            Some(p) => p,
            None => return NO_CONSTRAINT,
        };
        let mut arena = match self.nodes {
            Some(a) => a,
            None => return NO_CONSTRAINT,
        };
        let off = match pool.append(predicate) {
            Some(o) => o as u32,
            None => return NO_CONSTRAINT,
        };
        let mut rec = [0u8; CONSTRAINT_REC];
        rec[0] = CONSTRAINT_ATOMIC;
        Field::put32(&mut rec, 4, off);
        Field::put32(&mut rec, 8, predicate.len() as u32);
        let id = match arena.push(&rec) {
            Some(i) => i as u32,
            None => NO_CONSTRAINT,
        };
        self.names = Some(pool);
        self.nodes = Some(arena);
        id
    }

    pub fn combine(&mut self, kind: u8, left: u32, right: u32) -> u32 {
        let mut arena = match self.nodes {
            Some(a) => a,
            None => return NO_CONSTRAINT,
        };
        let mut rec = [0u8; CONSTRAINT_REC];
        rec[0] = kind;
        Field::put32(&mut rec, 4, left);
        Field::put32(&mut rec, 8, right);
        let id = match arena.push(&rec) {
            Some(i) => i as u32,
            None => NO_CONSTRAINT,
        };
        self.nodes = Some(arena);
        id
    }

    pub fn finish(&mut self) {
        if let Some(mut a) = self.nodes {
            a.free();
            self.nodes = None;
        }
        if let Some(mut p) = self.names {
            p.free();
            self.names = None;
        }
    }

    pub fn new() -> ConceptTable {
        ConceptTable {
            nodes: Arena::new(CONSTRAINT_REC, 64),
            names: BytePool::new(4096),
        }
    }

    pub fn subsumes(&self, a: u32, b: u32) -> bool {
        self.subsumes_depth(a, b, 0)
    }

    pub(super) fn subsumes_depth(&self, a: u32, b: u32, depth: u32) -> bool {
        if a == NO_CONSTRAINT || b == NO_CONSTRAINT || depth > 32 {
            return false;
        }
        let arena = match self.nodes {
            Some(ar) => ar,
            None => return false,
        };
        let mut ra = [0u8; CONSTRAINT_REC];
        let mut rb = [0u8; CONSTRAINT_REC];
        if !arena.get(a as usize, &mut ra) || !arena.get(b as usize, &mut rb) {
            return false;
        }
        let ka = ra[0];
        let kb = rb[0];
        if kb == CONSTRAINT_AND {
            let l = Field::get32(&rb, 4);
            let r = Field::get32(&rb, 8);
            return self.subsumes_depth(a, l, depth + 1) && self.subsumes_depth(a, r, depth + 1);
        }
        if ka == CONSTRAINT_OR {
            let l = Field::get32(&ra, 4);
            let r = Field::get32(&ra, 8);
            return self.subsumes_depth(l, b, depth + 1) && self.subsumes_depth(r, b, depth + 1);
        }
        if kb == CONSTRAINT_OR {
            let l = Field::get32(&rb, 4);
            let r = Field::get32(&rb, 8);
            return self.subsumes_depth(a, l, depth + 1) || self.subsumes_depth(a, r, depth + 1);
        }
        if ka == CONSTRAINT_AND {
            let l = Field::get32(&ra, 4);
            let r = Field::get32(&ra, 8);
            return self.subsumes_depth(l, b, depth + 1) || self.subsumes_depth(r, b, depth + 1);
        }
        let pool = match self.names {
            Some(p) => p,
            None => return false,
        };
        let la = Field::get32(&ra, 8) as usize;
        let lb = Field::get32(&rb, 8) as usize;
        if la != lb || la > 512 {
            return false;
        }
        let mut ba = [0u8; 512];
        let mut bb = [0u8; 512];
        let na = pool.read(Field::get32(&ra, 4) as usize, la, &mut ba);
        let nb = pool.read(Field::get32(&rb, 4) as usize, lb, &mut bb);
        na == nb && ba[..na] == bb[..nb]
    }
}
