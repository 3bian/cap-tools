// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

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
use cap_common::lisp::node::NO_NODE;
use cap_common::text::word_buf::WordBuf;

const ALTERNATIVES: u8 = 6;
const ARMS: usize = 256;
const BINDINGS: usize = 32;
const CASE: u8 = 1;
const CHOICES: usize = 64;
const DEREF: u8 = 3;
const FIELD: u8 = 1;
const INDEX: u8 = 2;
const KEY: usize = 48;
const LITERAL: u8 = 4;
const NONE: u8 = 3;
const PAYLOAD: u8 = 4;
const RANGE: u8 = 5;
const SOME: u8 = 2;
const STEPS: usize = 8;
const TESTS: usize = 32;

#[derive(Clone, Copy)]
struct Binding {
    name: WordBuf,
    mode: u8,
    path: Path,
}

#[derive(Clone, Copy)]
struct Path {
    steps: [Step; STEPS],
    count: usize,
}

struct Pattern {
    root: WordBuf,
    bindings: [Binding; BINDINGS],
    binding_count: usize,
    tests: [Test; TESTS],
    test_count: usize,
    guard: u32,
    mutable: bool,
    alternatives: [u32; CHOICES],
    alternative_count: usize,
}

#[derive(Clone, Copy)]
struct Step {
    kind: u8,
    key: WordBuf,
}

#[derive(Clone, Copy)]
struct Test {
    kind: u8,
    path: Path,
    key: WordBuf,
    low: u32,
    high: u32,
}

impl Path {
    fn extends(&self, prefix: &Path) -> bool {
        if self.count < prefix.count {
            return false;
        }
        let mut i = 0;
        while i < prefix.count {
            let a = &self.steps[i];
            let b = &prefix.steps[i];
            if a.kind != b.kind || a.key.as_slice() != b.key.as_slice() {
                return false;
            }
            i += 1;
        }
        true
    }

    fn new() -> Path {
        Path {
            steps: [Step {
                kind: 0,
                key: WordBuf::new(),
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
        let _ = s.key.set(key);
        self.count += 1;
        true
    }
}

impl Pattern {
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

    fn new() -> Pattern {
        Pattern {
            root: WordBuf::new(),
            bindings: [Binding {
                name: WordBuf::new(),
                mode: 0,
                path: Path::new(),
            }; BINDINGS],
            binding_count: 0,
            tests: [Test {
                kind: 0,
                path: Path::new(),
                key: WordBuf::new(),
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
        self.root.as_slice()
    }

    fn rooted(&mut self, root: &[u8]) -> bool {
        if self.root.is_empty() {
            if root.len() > KEY {
                return false;
            }
            return self.root.set(root);
        }
        self.root() == root
    }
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

fn is_temporary(name: &[u8], letter: u8) -> bool {
    name.len() >= 3 && name[0] == b'_' && name[1] == letter && all_digits(&name[2..])
}
