// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::options::arguments::Arguments;
use cap_common::options::common::Common;
use cap_common::options::flag::Flag;
use cap_common::options::takes::Takes;
use cap_common::report::color::Color;
use cap_common::system::system::System;

pub use crate::usage::Usage;
pub use crate::words::Words;

pub static FLAGS: [Flag; 12] = [
    Flag::new(
        b"FILES",
        Takes::Position,
        b"",
        b"Cap LISP, .proof.lisp, .facts, or project.lisp files",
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
        b"--linked",
        Takes::Value,
        b"FILE",
        b"mark FILE as part of the verified linked build; repeatable",
    ),
    Flag::new(
        b"--manifest",
        Takes::Value,
        b"FILE",
        b"audit Stage 5 whole-tree facts beside a .build.lisp manifest",
    ),
    Flag::new(
        b"--no-color",
        Takes::Nothing,
        b"",
        b"disable colour in human diagnostics",
    ),
    Flag::new(
        b"--no-semantic",
        Takes::Nothing,
        b"",
        b"disable semantic :pre unsatisfiability checking",
    ),
    Flag::new(
        b"--proofs-dir",
        Takes::Value,
        b"DIR",
        b"directory containing proof-internal modules",
    ),
    Flag::new(
        b"--rules",
        Takes::Value,
        b"FILE",
        b"load custom (policy ...) rules from FILE; repeatable",
    ),
    Flag::new(
        b"--specs-dir",
        Takes::Value,
        b"DIR",
        b"directory containing specification modules (forbid imports from proofs)",
    ),
    Flag::new(
        b"--strict",
        Takes::Nothing,
        b"",
        b"promote all policy warnings to errors",
    ),
];
pub const PATH: usize = 4096;

pub struct Options {
    pub common: Common,
    pub inputs: Words,
    pub manifest: [u8; PATH],
    pub manifest_length: usize,
    pub facts: [u8; PATH],
    pub facts_length: usize,
    pub specs_dir: [u8; PATH],
    pub specs_dir_length: usize,
    pub proofs_dir: [u8; PATH],
    pub proofs_dir_length: usize,
    pub linked_modules: Words,
    pub policy_rules: Words,
    pub policy_allow: Words,
    pub policy_deny: Words,
    pub no_semantic: bool,
    pub strict: bool,
}

impl Options {
    pub fn facts(&self) -> &[u8] {
        &self.facts[..self.facts_length]
    }

    pub fn manifest(&self) -> &[u8] {
        &self.manifest[..self.manifest_length]
    }

    pub fn new() -> Options {
        Options {
            common: Common::new(),
            inputs: Words::new(),
            manifest: [0; PATH],
            manifest_length: 0,
            facts: [0; PATH],
            facts_length: 0,
            specs_dir: [0; PATH],
            specs_dir_length: 0,
            proofs_dir: [0; PATH],
            proofs_dir_length: 0,
            linked_modules: Words::new(),
            policy_rules: Words::new(),
            policy_allow: Words::new(),
            policy_deny: Words::new(),
            no_semantic: false,
            strict: false,
        }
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
            } else if flag == b"--manifest" {
                match keep(&mut self.manifest, v) {
                    Some(n) => {
                        self.manifest_length = n;
                        true
                    }
                    None => false,
                }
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
            } else if flag == b"--specs-dir" {
                match keep(&mut self.specs_dir, v) {
                    Some(n) => {
                        self.specs_dir_length = n;
                        true
                    }
                    None => false,
                }
            } else if flag == b"--proofs-dir" {
                match keep(&mut self.proofs_dir, v) {
                    Some(n) => {
                        self.proofs_dir_length = n;
                        true
                    }
                    None => false,
                }
            } else if flag == b"--linked" {
                !v.is_empty() && self.linked_modules.add(v)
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

    pub fn proofs_dir(&self) -> &[u8] {
        &self.proofs_dir[..self.proofs_dir_length]
    }

    pub fn specs_dir(&self) -> &[u8] {
        &self.specs_dir[..self.specs_dir_length]
    }
}

fn keep(to: &mut [u8; PATH], from: &[u8]) -> Option<usize> {
    if from.is_empty() || from.len() > PATH {
        return None;
    }
    to[..from.len()].copy_from_slice(from);
    Some(from.len())
}
