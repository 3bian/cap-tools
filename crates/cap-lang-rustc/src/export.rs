// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;

mod atomics;
mod expressions;
mod generic;
mod items;
mod macros;
mod matches;
mod patterns;
mod reading;
mod statements;
mod types;

pub use cap_common::export::blocks::{ITEMS, Placing};
const STEPS: usize = 8;
const KEY: usize = 48;
const BINDINGS: usize = 32;
const TESTS: usize = 32;
const ARMS: usize = 256;

const FIELD: u8 = 1;
const INDEX: u8 = 2;
const DEREF: u8 = 3;
const PAYLOAD: u8 = 4;

const CASE: u8 = 1;
const SOME: u8 = 2;
const NONE: u8 = 3;
const LITERAL: u8 = 4;
const RANGE: u8 = 5;
const ALTERNATIVES: u8 = 6;
const CHOICES: usize = 64;

#[derive(Clone, Copy)]
struct Step {
    kind: u8,
    key: [u8; KEY],
    length: usize,
}

#[derive(Clone, Copy)]
struct Path {
    steps: [Step; STEPS],
    count: usize,
}

impl Path {
    fn new() -> Path {
        Path {
            steps: [Step {
                kind: 0,
                key: [0; KEY],
                length: 0,
            }; STEPS],
            count: 0,
        }
    }

    fn push(&mut self, kind: u8, key: &[u8]) -> bool {
        if self.count == STEPS || key.len() > KEY {
            return false;
        }
        let s = &mut self.steps[self.count];
        s.kind = kind;
        s.key[..key.len()].copy_from_slice(key);
        s.length = key.len();
        self.count += 1;
        true
    }

    fn extends(&self, prefix: &Path) -> bool {
        if self.count < prefix.count {
            return false;
        }
        let mut i = 0;
        while i < prefix.count {
            let a = &self.steps[i];
            let b = &prefix.steps[i];
            if a.kind != b.kind || a.key[..a.length] != b.key[..b.length] {
                return false;
            }
            i += 1;
        }
        true
    }
}

#[derive(Clone, Copy)]
struct Binding {
    name: [u8; KEY],
    length: usize,
    mode: u8,
    path: Path,
}

#[derive(Clone, Copy)]
struct Test {
    kind: u8,
    path: Path,
    key: [u8; KEY],
    length: usize,
    low: u32,
    high: u32,
}

struct Pattern {
    root: [u8; KEY],
    root_length: usize,
    bindings: [Binding; BINDINGS],
    binding_count: usize,
    tests: [Test; TESTS],
    test_count: usize,
    guard: u32,
    mutable: bool,
    alternatives: [u32; CHOICES],
    alternative_count: usize,
}

impl Pattern {
    fn new() -> Pattern {
        Pattern {
            root: [0; KEY],
            root_length: 0,
            bindings: [Binding {
                name: [0; KEY],
                length: 0,
                mode: 0,
                path: Path::new(),
            }; BINDINGS],
            binding_count: 0,
            tests: [Test {
                kind: 0,
                path: Path::new(),
                key: [0; KEY],
                length: 0,
                low: NO_NODE,
                high: NO_NODE,
            }; TESTS],
            test_count: 0,
            guard: NO_NODE,
            mutable: false,
            alternatives: [NO_NODE; CHOICES],
            alternative_count: 0,
        }
    }

    fn root(&self) -> &[u8] {
        &self.root[..self.root_length]
    }

    fn rooted(&mut self, root: &[u8]) -> bool {
        if self.root_length == 0 {
            if root.len() > KEY {
                return false;
            }
            self.root[..root.len()].copy_from_slice(root);
            self.root_length = root.len();
            return true;
        }
        self.root() == root
    }

    fn has_pattern_test(&self) -> bool {
        let mut i = 0;
        while i < self.test_count {
            let k = self.tests[i].kind;
            if k == CASE || k == SOME || k == NONE {
                return true;
            }
            i += 1;
        }
        false
    }
}

fn is_temporary(name: &[u8], letter: u8) -> bool {
    name.len() >= 3 && name[0] == b'_' && name[1] == letter && all_digits(&name[2..])
}

fn all_digits(s: &[u8]) -> bool {
    let mut i = 0;
    while i < s.len() {
        if !s[i].is_ascii_digit() {
            return false;
        }
        i += 1;
    }
    true
}
