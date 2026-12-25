// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::options::arguments::Arguments;
use cap_common::options::common::Common;
use cap_common::options::flag::Flag;
use cap_common::options::takes::Takes;
use cap_common::report::color::Color;
use cap_common::system::system::System;

pub const PATH: usize = 4096;
const MAX_WORDS: usize = 128;
const WORD_BYTES: usize = 16384;

pub struct Words {
    data: [u8; WORD_BYTES],
    starts: [usize; MAX_WORDS],
    lengths: [usize; MAX_WORDS],
    used: usize,
    count: usize,
}

impl Words {
    pub fn new() -> Words {
        Words {
            data: [0; WORD_BYTES],
            starts: [0; MAX_WORDS],
            lengths: [0; MAX_WORDS],
            used: 0,
            count: 0,
        }
    }

    pub fn add(&mut self, word: &[u8]) -> bool {
        if self.count >= MAX_WORDS || self.used + word.len() > WORD_BYTES {
            return false;
        }
        self.starts[self.count] = self.used;
        self.lengths[self.count] = word.len();
        self.data[self.used..self.used + word.len()].copy_from_slice(word);
        self.used += word.len();
        self.count += 1;
        true
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn get(&self, index: usize) -> &[u8] {
        let s = self.starts[index];
        let n = self.lengths[index];
        &self.data[s..s + n]
    }
}

pub static FLAGS: [Flag; 8] = [
    Flag::new(
        b"FILES",
        Takes::Position,
        b"",
        b"Cap LISP, .proof.lisp, .facts, or project.lisp files",
    ),
    Flag::new(
        b"--rules",
        Takes::Value,
        b"FILE",
        b"load custom (policy ...) rules from FILE; repeatable",
    ),
    Flag::new(
        b"--no-semantic",
        Takes::Nothing,
        b"",
        b"disable semantic :pre unsatisfiability checking",
    ),
    Flag::new(
        b"--strict",
        Takes::Nothing,
        b"",
        b"promote all policy warnings to errors",
    ),
    Flag::new(
        b"--allow",
        Takes::Value,
        b"CODE",
        b"suppress policy code(s), comma-separated; repeatable",
    ),
    Flag::new(
        b"--deny",
        Takes::Value,
        b"CODE",
        b"promote policy code(s) to error, comma-separated; repeatable",
    ),
    Flag::new(
        b"--facts",
        Takes::Value,
        b"FILE",
        b"write policy_finding facts to FILE",
    ),
    Flag::new(
        b"--no-color",
        Takes::Nothing,
        b"",
        b"disable colour in human diagnostics",
    ),
];

pub struct Usage {
    pub code: &'static [u8],
    pub detail: [u8; 256],
    pub length: usize,
}

impl Usage {
    pub fn new(code: &'static [u8], parts: &[&[u8]]) -> Usage {
        let mut detail = [0u8; 256];
        let mut n = 0;
        let mut k = 0;
        while k < parts.len() {
            let p = parts[k];
            let mut i = 0;
            while i < p.len() && n < detail.len() {
                detail[n] = p[i];
                n += 1;
                i += 1;
            }
            k += 1;
        }
        Usage {
            code,
            detail,
            length: n,
        }
    }

    pub fn text(&self) -> &[u8] {
        &self.detail[..self.length]
    }
}

pub struct Options {
    pub common: Common,
    pub inputs: Words,
    pub facts: [u8; PATH],
    pub facts_length: usize,
    pub policy_rules: Words,
    pub policy_allow: Words,
    pub policy_deny: Words,
    pub no_semantic: bool,
    pub strict: bool,
}

fn keep(to: &mut [u8; PATH], from: &[u8]) -> Option<usize> {
    if from.is_empty() || from.len() > PATH {
        return None;
    }
    to[..from.len()].copy_from_slice(from);
    Some(from.len())
}

impl Options {
    pub fn new() -> Options {
        Options {
            common: Common::new(),
            inputs: Words::new(),
            facts: [0; PATH],
            facts_length: 0,
            policy_rules: Words::new(),
            policy_allow: Words::new(),
            policy_deny: Words::new(),
            no_semantic: false,
            strict: false,
        }
    }

    pub fn facts(&self) -> &[u8] {
        &self.facts[..self.facts_length]
    }

    #[allow(clippy::result_large_err)]
    pub fn parse(&mut self, system: &mut System, arguments: &mut Arguments) -> Result<(), Usage> {
        loop {
            match arguments.next(system) {
                Ok(false) => return Ok(()),
                Ok(true) => {}
                Err(code) => return Err(Usage::new(code, &[arguments.value()])),
            }
            match self.common.parse(arguments) {
                Ok(true) => continue,
                Ok(false) => {}
                Err(code) => return Err(Usage::new(code, &[arguments.value()])),
            }
            let flag: &[u8] = match arguments.flag() {
                Some(f) => f.name,
                None => b"",
            };
            let v = arguments.value();
            let ok = if flag.is_empty() {
                self.inputs.add(v)
            } else if flag == b"--facts" {
                match keep(&mut self.facts, v) {
                    Some(n) => {
                        self.facts_length = n;
                        true
                    }
                    None => false,
                }
            } else if flag == b"--rules" {
                !v.is_empty() && self.policy_rules.add(v)
            } else if flag == b"--allow" {
                !v.is_empty() && self.policy_allow.add(v)
            } else if flag == b"--deny" {
                !v.is_empty() && self.policy_deny.add(v)
            } else if flag == b"--no-semantic" {
                self.no_semantic = true;
                true
            } else if flag == b"--strict" {
                self.strict = true;
                true
            } else if flag == b"--no-color" {
                self.common.color = Color::Never;
                true
            } else {
                false
            };
            if !ok {
                if flag.is_empty() {
                    return Err(Usage::new(b"C002", &[v]));
                }
                return Err(Usage::new(b"C002", &[flag, b" ", v]));
            }
        }
    }
}
