// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::options::arguments::Arguments;
use cap_common::options::common::Common;
use cap_common::options::flag::Flag;
use cap_common::options::takes::Takes;
use cap_common::report::color::Color;
use cap_common::system::system::System;
use cap_common::target::target::{TARGET_FLAGS, Target};
use cap_compat::words::Words;

use crate::command::Command;
use cap_common::language::Language;

pub const PATH: usize = 4096;

pub static BUILD_FLAGS: [Flag; 25] = [
    Flag::new(
        b"FILES",
        Takes::Position,
        b"",
        b"sources, assembly and objects, by extension (cap help)",
    ),
    Flag::new(
        b"-o",
        Takes::Value,
        b"FILE",
        b"the program to write (default a.out)",
    ),
    Flag::new(
        b"--release",
        Takes::Nothing,
        b"",
        b"run cap-opt on each unit's LISP and assembly",
    ),
    Flag::new(
        b"--facts",
        Takes::Value,
        b"FILE",
        b"write the compilation and every unit's facts to FILE",
    ),
    Flag::new(
        b"--ignore-spatial",
        Takes::Nothing,
        b"",
        b"C, C++: compile regions not proven spatially safe",
    ),
    Flag::new(
        b"--ignore-temporal",
        Takes::Nothing,
        b"",
        b"C, C++: compile regions not proven temporally safe",
    ),
    Flag::new(
        b"--ignore-raii",
        Takes::Nothing,
        b"",
        b"allow unproven RAII ownership even under --strict",
    ),
    Flag::new(
        b"--strict-safety",
        Takes::Nothing,
        b"",
        b"treat unproven RAII, temporal and spatial as errors",
    ),
    Flag::new(
        b"--contracts",
        Takes::Value,
        b"FILE",
        b"contracts for the converters; repeatable",
    ),
    Flag::new(
        b"--emit-signatures",
        Takes::Value,
        b"FILE",
        b"write the one C or C++ file's signatures to FILE",
    ),
    Flag::new(
        b"--crate-type",
        Takes::Value,
        b"bin|lib",
        b"build one Rust file as a crate root with its `mod` files",
    ),
    Flag::new(
        b"--crate-name",
        Takes::Value,
        b"NAME",
        b"the crate's name (default the root file's stem)",
    ),
    Flag::new(
        b"--edition",
        Takes::Value,
        b"2021|2024",
        b"the crate's Rust edition (default 2024)",
    ),
    Flag::new(
        b"--cfg",
        Takes::Value,
        b"NAME[=\"VALUE\"]",
        b"set a #[cfg] name for the crate; repeatable",
    ),
    Flag::new(
        b"--extern",
        Takes::Value,
        b"NAME=PATH",
        b"a library crate built by cap (PATH.rlib); repeatable",
    ),
    Flag::new(
        b"--test",
        Takes::Nothing,
        b"",
        b"build one test program per #[test] function",
    ),
    Flag::new(
        b"--dep-info",
        Takes::Value,
        b"FILE",
        b"write the crate's files as a Makefile rule, OUT: FILES",
    ),
    Flag::new(
        b"--cache-dir",
        Takes::Value,
        b"DIR",
        b"cache interfaces, checks and objects in DIR",
    ),
    Flag::new(
        b"--watch",
        Takes::Nothing,
        b"",
        b"re-run on input file changes",
    ),
    Flag::new(
        b"--build-dir",
        Takes::Value,
        b"DIR",
        b"keep intermediate LISP in DIR (default .cap-build)",
    ),
    TARGET_FLAGS[0],
    TARGET_FLAGS[1],
    TARGET_FLAGS[2],
    TARGET_FLAGS[3],
    TARGET_FLAGS[4],
];

pub static CHECK_FLAGS: [Flag; 25] = [
    BUILD_FLAGS[0],
    BUILD_FLAGS[1],
    BUILD_FLAGS[2],
    BUILD_FLAGS[3],
    BUILD_FLAGS[4],
    BUILD_FLAGS[5],
    BUILD_FLAGS[6],
    BUILD_FLAGS[7],
    BUILD_FLAGS[8],
    BUILD_FLAGS[9],
    BUILD_FLAGS[10],
    BUILD_FLAGS[11],
    BUILD_FLAGS[12],
    BUILD_FLAGS[13],
    BUILD_FLAGS[14],
    Flag::new(
        b"--only",
        Takes::Value,
        b"PREFIX",
        b"check only functions starting with PREFIX",
    ),
    BUILD_FLAGS[16],
    BUILD_FLAGS[17],
    BUILD_FLAGS[18],
    BUILD_FLAGS[19],
    TARGET_FLAGS[0],
    TARGET_FLAGS[1],
    TARGET_FLAGS[2],
    TARGET_FLAGS[3],
    TARGET_FLAGS[4],
];

pub static CONVERT_FLAGS: [Flag; 13] = [
    Flag::new(
        b"FILE",
        Takes::Position,
        b"",
        b"a C, C++, Rust or Cap LISP file",
    ),
    Flag::new(
        b"--to",
        Takes::Value,
        b"c|c++|rust|lisp",
        b"the language to write",
    ),
    Flag::new(
        b"-o",
        Takes::Value,
        b"FILE",
        b"write to FILE (default standard output)",
    ),
    BUILD_FLAGS[4],
    BUILD_FLAGS[5],
    BUILD_FLAGS[6],
    BUILD_FLAGS[7],
    BUILD_FLAGS[8],
    TARGET_FLAGS[0],
    TARGET_FLAGS[1],
    TARGET_FLAGS[2],
    TARGET_FLAGS[3],
    TARGET_FLAGS[4],
];

pub static INFER_FLAGS: [Flag; 14] = [
    Flag::new(
        b"FILE",
        Takes::Position,
        b"",
        b"a checked Cap LISP file (default standard input)",
    ),
    Flag::new(
        b"-o",
        Takes::Value,
        b"FILE",
        b"write annotated Cap LISP to FILE (default standard output)",
    ),
    BUILD_FLAGS[3],
    BUILD_FLAGS[4],
    BUILD_FLAGS[5],
    BUILD_FLAGS[6],
    BUILD_FLAGS[7],
    BUILD_FLAGS[8],
    BUILD_FLAGS[9],
    TARGET_FLAGS[0],
    TARGET_FLAGS[1],
    TARGET_FLAGS[2],
    TARGET_FLAGS[3],
    TARGET_FLAGS[4],
];

pub static FMT_FLAGS: [Flag; 4] = [
    Flag::new(b"FILE", Takes::Position, b"", b"the LISP file to lay out"),
    Flag::new(
        b"-o",
        Takes::Value,
        b"FILE",
        b"write to FILE (default standard output)",
    ),
    Flag::new(
        b"--pretty",
        Takes::Nothing,
        b"",
        b"flatten lets, simplify begins and duplicate locs",
    ),
    Flag::new(
        b"--clojure",
        Takes::Nothing,
        b"",
        b"normalize tokens to Clojure-parseable syntax",
    ),
];

pub static EXPLAIN_FLAGS: [Flag; 1] = [Flag::new(
    b"CODE",
    Takes::Position,
    b"",
    b"a diagnostic code, such as L002",
)];

pub static INSTALL_FLAGS: [Flag; 1] = [Flag::new(
    b"DIR",
    Takes::Position,
    b"",
    b"the folder to install the programs into",
)];

pub static HELP_FLAGS: [Flag; 1] = [Flag::new(
    b"COMMAND",
    Takes::Position,
    b"",
    b"the command to describe",
)];

pub static LINT_FLAGS: [Flag; 3] = [
    Flag::new(
        b"FILES",
        Takes::Position,
        b"",
        b"Cap LISP files (.lisp, .cap); Rust files with --rust",
    ),
    Flag::new(
        b"--lint",
        Takes::Value,
        b"RULE=LEVEL",
        b"set a rule to off, info, warning or error; repeatable",
    ),
    Flag::new(
        b"--rust",
        Takes::Nothing,
        b"",
        b"apply the base-rust rule to Rust sources instead",
    ),
];

pub static POLICY_FLAGS: [Flag; 8] = [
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

pub static NO_FLAGS: [Flag; 0] = [];

pub fn table(command: Command) -> (&'static [Flag], &'static [u8], &'static [u8]) {
    match command {
        Command::Build => (
            &BUILD_FLAGS,
            b"cap build",
            b"Convert, check, assemble and link a program (specification section 13.1).",
        ),
        Command::Check => (
            &CHECK_FLAGS,
            b"cap check",
            b"Convert and check; nothing is assembled or linked.",
        ),
        Command::Convert => (
            &CONVERT_FLAGS,
            b"cap convert",
            b"Convert between C, C++, Rust and Cap LISP.",
        ),
        Command::Fmt => (
            &FMT_FLAGS,
            b"cap fmt",
            b"Print a LISP file in canonical layout (design D22).",
        ),
        Command::Explain => (
            &EXPLAIN_FLAGS,
            b"cap explain",
            b"Describe a diagnostic code.",
        ),
        Command::Install => (
            &INSTALL_FLAGS,
            b"cap install",
            b"Install every Cap program into DIR under each of its installed names.",
        ),
        Command::Help => (
            &HELP_FLAGS,
            b"cap help",
            b"Describe cap or one of its commands.",
        ),
        Command::Lint => (
            &LINT_FLAGS,
            b"cap lint",
            b"Check Cap LISP against the lint rules of tables/lint (cap explain W001).",
        ),
        Command::Version => (&NO_FLAGS, b"cap version", b"Print cap's version."),
        Command::Targets => (
            &NO_FLAGS,
            b"cap targets",
            b"List the targets: capabilities, pointers and emulator (design D23).",
        ),
        Command::Query => (&NO_FLAGS, b"cap query", b"Run cap-query."),
        Command::Test => (&NO_FLAGS, b"cap test", b"Run cap-test."),
        Command::Make => (&NO_FLAGS, b"cap make", b"Run cap-make."),
        Command::Policy => (
            &POLICY_FLAGS,
            b"cap policy",
            b"Audit contracts, proofs and trust boundaries (cap explain P001).",
        ),
        Command::Prove => (
            &NO_FLAGS,
            b"cap prove",
            b"Run cap-prove: formal verification and RV64I translation validation.",
        ),
        Command::Infer => (
            &INFER_FLAGS,
            b"cap infer",
            b"Run cap-infer: RAII, temporal and spatial safety inference on Cap LISP.",
        ),
    }
}

pub struct Usage {
    pub code: &'static [u8],
    pub detail: [u8; 256],
    pub length: usize,
}

impl Usage {
    pub fn new(code: &'static [u8], parts: &[&[u8]]) -> Usage {
        let mut u = Usage {
            code,
            detail: [0; 256],
            length: 0,
        };
        let mut k = 0;
        while k < parts.len() {
            let p = parts[k];
            let mut i = 0;
            while i < p.len() && u.length < 256 {
                u.detail[u.length] = p[i];
                u.length += 1;
                i += 1;
            }
            k += 1;
        }
        u
    }

    pub fn text(&self) -> &[u8] {
        &self.detail[..self.length]
    }
}

pub struct Options {
    pub command: Command,
    pub common: Common,
    pub target: Target,
    pub inputs: Words,
    pub target_flags: Words,
    pub common_flags: Words,
    pub contracts: Words,
    pub ignore_spatial: bool,
    pub ignore_temporal: bool,
    pub ignore_raii: bool,
    pub strict_safety: bool,
    pub release: bool,
    pub output: [u8; PATH],
    pub output_length: usize,
    pub facts: [u8; PATH],
    pub facts_length: usize,
    pub signatures: [u8; PATH],
    pub signatures_length: usize,
    pub to: Option<Language>,
    pub lint: Words,
    pub rust: bool,
    pub crate_type: [u8; 16],
    pub crate_type_length: usize,
    pub crate_name: [u8; 256],
    pub crate_name_length: usize,
    pub edition: [u8; 8],
    pub edition_length: usize,
    pub cfg: Words,
    pub externs: Words,
    pub test: bool,
    pub dep_info: [u8; PATH],
    pub dep_info_length: usize,
    pub only: [u8; 256],
    pub only_length: usize,
    pub build_dir: [u8; PATH],
    pub build_dir_length: usize,
    pub cache_dir: [u8; PATH],
    pub cache_dir_length: usize,
    pub watch: bool,
    pub pretty: bool,
    pub clojure: bool,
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
    pub fn new(command: Command) -> Options {
        Options {
            command,
            common: Common::new(),
            target: Target::new(),
            inputs: Words::new(),
            target_flags: Words::new(),
            common_flags: Words::new(),
            contracts: Words::new(),
            ignore_spatial: false,
            ignore_temporal: false,
            ignore_raii: false,
            strict_safety: false,
            release: false,
            output: [0; PATH],
            output_length: 0,
            facts: [0; PATH],
            facts_length: 0,
            signatures: [0; PATH],
            signatures_length: 0,
            to: None,
            lint: Words::new(),
            rust: false,
            crate_type: [0; 16],
            crate_type_length: 0,
            crate_name: [0; 256],
            crate_name_length: 0,
            edition: [0; 8],
            edition_length: 0,
            cfg: Words::new(),
            externs: Words::new(),
            test: false,
            dep_info: [0; PATH],
            dep_info_length: 0,
            only: [0; 256],
            only_length: 0,
            build_dir: [0; PATH],
            build_dir_length: 0,
            cache_dir: [0; PATH],
            cache_dir_length: 0,
            watch: false,
            pretty: false,
            clojure: false,
            policy_rules: Words::new(),
            policy_allow: Words::new(),
            policy_deny: Words::new(),
            no_semantic: false,
            strict: false,
        }
    }

    pub fn only(&self) -> &[u8] {
        &self.only[..self.only_length]
    }

    pub fn build_dir(&self) -> &[u8] {
        if self.build_dir_length > 0 {
            &self.build_dir[..self.build_dir_length]
        } else {
            b".cap-build"
        }
    }

    pub fn cache_dir(&self) -> &[u8] {
        &self.cache_dir[..self.cache_dir_length]
    }

    pub fn output(&self) -> &[u8] {
        &self.output[..self.output_length]
    }

    pub fn facts(&self) -> &[u8] {
        &self.facts[..self.facts_length]
    }

    pub fn signatures(&self) -> &[u8] {
        &self.signatures[..self.signatures_length]
    }

    #[allow(clippy::result_large_err)]
    pub fn parse(&mut self, system: &mut System, arguments: &mut Arguments) -> Result<(), Usage> {
        let mut named = false;
        loop {
            match arguments.next(system) {
                Ok(false) => return Ok(()),
                Ok(true) => {}
                Err(code) => return Err(Usage::new(code, &[arguments.value()])),
            }
            if let Some(f) = arguments.flag()
                && (f.name == b"-q"
                    || f.name == b"-v"
                    || f.name == b"--color"
                    || f.name == b"--message-format"
                    || f.name == b"--window-pages")
            {
                let mut ok = self.common_flags.add(f.name);
                if f.takes == Takes::Value {
                    ok = ok && self.common_flags.add(arguments.value());
                }
                if !ok {
                    return Err(Usage::new(b"C002", &[b"the command line is too long"]));
                }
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
            match self.target.parse(flag, v) {
                Ok(true) => {
                    if !self.target_flags.add(flag) || !self.target_flags.add(v) {
                        return Err(Usage::new(b"C002", &[b"the command line is too long"]));
                    }
                    continue;
                }
                Ok(false) => {}
                Err(p) => return Err(Usage::new(p.code, &[p.text()])),
            }
            let ok = if flag.is_empty() {
                if !named {
                    named = true;
                    true
                } else {
                    self.inputs.add(v)
                }
            } else if flag == b"-o" {
                match keep(&mut self.output, v) {
                    Some(n) => {
                        self.output_length = n;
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
            } else if flag == b"--emit-signatures" {
                match keep(&mut self.signatures, v) {
                    Some(n) => {
                        self.signatures_length = n;
                        true
                    }
                    None => false,
                }
            } else if flag == b"--contracts" {
                self.contracts.add(flag) && self.contracts.add(v)
            } else if flag == b"--release" {
                self.release = true;
                true
            } else if flag == b"--ignore-spatial" {
                self.ignore_spatial = true;
                true
            } else if flag == b"--ignore-temporal" {
                self.ignore_temporal = true;
                true
            } else if flag == b"--ignore-raii" {
                self.ignore_raii = true;
                true
            } else if flag == b"--strict-safety" {
                self.strict_safety = true;
                true
            } else if flag == b"--lint" {
                self.lint.add(v)
            } else if flag == b"--rust" {
                self.rust = true;
                true
            } else if flag == b"--crate-type" {
                if v == b"bin" || v == b"lib" || v == b"rlib" {
                    self.crate_type[..v.len()].copy_from_slice(v);
                    self.crate_type_length = v.len();
                    true
                } else {
                    false
                }
            } else if flag == b"--crate-name" {
                if v.is_empty() || v.len() > self.crate_name.len() {
                    false
                } else {
                    self.crate_name[..v.len()].copy_from_slice(v);
                    self.crate_name_length = v.len();
                    true
                }
            } else if flag == b"--edition" {
                if v == b"2021" || v == b"2024" {
                    self.edition[..4].copy_from_slice(v);
                    self.edition_length = 4;
                    true
                } else {
                    false
                }
            } else if flag == b"--cfg" {
                !v.is_empty() && self.cfg.add(v)
            } else if flag == b"--extern" {
                !v.is_empty() && self.externs.add(v)
            } else if flag == b"--dep-info" {
                match keep(&mut self.dep_info, v) {
                    Some(n) => {
                        self.dep_info_length = n;
                        true
                    }
                    None => false,
                }
            } else if flag == b"--only" {
                if v.is_empty() || v.len() > self.only.len() {
                    false
                } else {
                    self.only[..v.len()].copy_from_slice(v);
                    self.only_length = v.len();
                    true
                }
            } else if flag == b"--build-dir" {
                match keep(&mut self.build_dir, v) {
                    Some(n) => {
                        self.build_dir_length = n;
                        true
                    }
                    None => false,
                }
            } else if flag == b"--cache-dir" {
                match keep(&mut self.cache_dir, v) {
                    Some(n) => {
                        self.cache_dir_length = n;
                        true
                    }
                    None => false,
                }
            } else if flag == b"--watch" {
                self.watch = true;
                true
            } else if flag == b"--pretty" {
                self.pretty = true;
                true
            } else if flag == b"--clojure" {
                self.clojure = true;
                true
            } else if flag == b"--test" {
                self.test = true;
                true
            } else if flag == b"--to" {
                self.to = Language::from_name(v);
                self.to.is_some()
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
