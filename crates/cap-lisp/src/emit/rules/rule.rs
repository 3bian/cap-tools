// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::field::Field;

use crate::shape::word::Word;

use super::CONSTRAINTS;
use super::Constraint;
use super::RULE;
use super::SELECT;
use super::TOKENS;
use super::Tokens;
use super::W;
use super::put_word;
use super::read_word;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    pub name: Word,
    pub op: Word,
    pub priority: i32,
    pub usable: bool,
    pub pattern: u64,
    pub steps: u64,
    pub step_count: u32,
    pub types: Tokens,
    pub any: Tokens,
    pub results: Tokens,
    pub constraints: [Constraint; CONSTRAINTS],
    pub constraint_count: usize,
    pub next: u32,
    pub file: u8,
    pub kind: u8,
    pub pattern_count: u8,
    pub requires: bool,
}

impl Rule {
    pub(super) fn new() -> Rule {
        Rule {
            name: Word::empty(),
            op: Word::empty(),
            priority: 0,
            usable: true,
            pattern: 0,
            steps: 0,
            step_count: 0,
            types: Tokens::new(),
            any: Tokens::new(),
            results: Tokens::new(),
            constraints: [Constraint {
                variable: Word::empty(),
                kind: 0,
                bits: 0,
            }; CONSTRAINTS],
            constraint_count: 0,
            next: u32::MAX,
            file: 0,
            kind: SELECT,
            pattern_count: 0,
            requires: false,
        }
    }

    pub(super) fn read(b: &[u8; RULE]) -> Rule {
        let mut r = Rule::new();
        r.name = read_word(b, 0);
        r.op = read_word(b, W);
        let mut at = 2 * W;
        let mut p = [0u8; 4];
        p.copy_from_slice(&b[at..at + 4]);
        r.priority = i32::from_le_bytes(p);
        r.usable = b[at + 4] != 0;
        r.file = b[at + 5];
        r.kind = b[at + 6];
        r.pattern_count = b[at + 7] & 0x7f;
        r.requires = b[at + 7] & 0x80 != 0;
        r.pattern = Field::get64(b, at + 8);
        r.steps = Field::get64(b, at + 16);
        r.step_count = Field::get32(b, at + 24);
        r.next = Field::get32(b, at + 28);
        at += 32;
        let mut lists = [Tokens::new(); 3];
        let mut l = 0;
        while l < 3 {
            lists[l].count = b[at] as usize;
            at += 1;
            let mut i = 0;
            while i < TOKENS {
                lists[l].words[i] = read_word(b, at);
                at += W;
                i += 1;
            }
            l += 1;
        }
        r.types = lists[0];
        r.any = lists[1];
        r.results = lists[2];
        r.constraint_count = b[at] as usize;
        at += 1;
        let mut i = 0;
        while i < CONSTRAINTS {
            r.constraints[i].variable = read_word(b, at);
            r.constraints[i].kind = b[at + W];
            r.constraints[i].bits = Field::get32(b, at + W + 1);
            at += W + 5;
            i += 1;
        }
        r
    }

    pub(super) fn write(&self, b: &mut [u8; RULE]) {
        put_word(b, 0, &self.name);
        put_word(b, W, &self.op);
        let mut at = 2 * W;
        b[at..at + 4].copy_from_slice(&self.priority.to_le_bytes());
        b[at + 4] = self.usable as u8;
        b[at + 5] = self.file;
        b[at + 6] = self.kind;
        b[at + 7] = self.pattern_count | ((self.requires as u8) << 7);
        b[at + 8..at + 16].copy_from_slice(&self.pattern.to_le_bytes());
        b[at + 16..at + 24].copy_from_slice(&self.steps.to_le_bytes());
        b[at + 24..at + 28].copy_from_slice(&self.step_count.to_le_bytes());
        b[at + 28..at + 32].copy_from_slice(&self.next.to_le_bytes());
        at += 32;
        let lists = [&self.types, &self.any, &self.results];
        let mut l = 0;
        while l < 3 {
            b[at] = lists[l].count as u8;
            at += 1;
            let mut i = 0;
            while i < TOKENS {
                put_word(b, at, &lists[l].words[i]);
                at += W;
                i += 1;
            }
            l += 1;
        }
        b[at] = self.constraint_count as u8;
        at += 1;
        let mut i = 0;
        while i < CONSTRAINTS {
            put_word(b, at, &self.constraints[i].variable);
            b[at + W] = self.constraints[i].kind;
            b[at + W + 1..at + W + 5].copy_from_slice(&self.constraints[i].bits.to_le_bytes());
            at += W + 5;
            i += 1;
        }
    }
}
