// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::parse::dialect::{DEFAULT, DIALECTS, Dialect};
use cap_common::options::arguments::Arguments;
use cap_common::options::common::{UNIT_FLAG, parse_unit};
use cap_common::options::flag::Flag;
use cap_common::options::takes::Takes;
use cap_common::target::target::{TARGET_FLAGS, Target};

pub const PATH: usize = 1024;
pub const DEFINES: usize = 16384;

pub static FLAGS: [Flag; 36] = [
    Flag::new(
        b"PASS",
        Takes::Position,
        b"",
        b"parse (the default), type, infer, import (all three), or export (Cap LISP to C)",
    ),
    Flag::new(
        b"INPUT",
        Takes::Position,
        b"",
        b"the C file to read; standard input when omitted",
    ),
    Flag::new(b"-o", Takes::Value, b"FILE", b"write the output to FILE"),
    Flag::new(
        b"-I",
        Takes::Value,
        b"DIR",
        b"search DIR for included files, in order",
    ),
    Flag::new(
        b"-D",
        Takes::Value,
        b"NAME[=VALUE]",
        b"define macro NAME (as 1 if no VALUE)",
    ),
    Flag::new(b"-U", Takes::Value, b"NAME", b"forget macro NAME"),
    Flag::new(
        b"-std",
        Takes::Value,
        b"DIALECT",
        b"c99, gnu99, c11, gnu11, c17 or gnu17 (default gnu11); c++23 or gnu++23 for C++ (default c++23)",
    ),
    Flag::new(
        b"--language",
        Takes::Value,
        b"c|c++",
        b"c or c++ (default: c++ when run as cap-lang-c++ or given a C++ -std, else c)",
    ),
    Flag::new(
        b"-E",
        Takes::Nothing,
        b"",
        b"write the preprocessed tokens instead of LISP",
    ),
    Flag::new(
        b"-dM",
        Takes::Nothing,
        b"",
        b"with -E, write the macros defined at the end instead",
    ),
    Flag::new(
        b"-include",
        Takes::Value,
        b"FILE",
        b"read FILE first, as if #include \"FILE\" began the input",
    ),
    Flag::new(
        b"-undef",
        Takes::Nothing,
        b"",
        b"do not define standard or target predefined macros",
    ),
    Flag::new(
        b"--assembler",
        Takes::Nothing,
        b"",
        b"preprocess as assembler-with-cpp regardless of suffix",
    ),
    Flag::new(
        b"--facts",
        Takes::Value,
        b"FILE",
        b"write the origins of macros and includes to FILE",
    ),
    Flag::new(
        b"--deps-out",
        Takes::Value,
        b"FILE",
        b"write only unique included file paths to FILE (lightweight -MMD support)",
    ),
    UNIT_FLAG,
    Flag::new(
        b"--gcc-version",
        Takes::Value,
        b"X.Y.Z",
        b"define __GNUC__ and its fellows as GCC X.Y.Z would",
    ),
    Flag::new(
        b"-C",
        Takes::Nothing,
        b"",
        b"with -E, keep comments outside directives in the output",
    ),
    Flag::new(
        b"--clang-version",
        Takes::Value,
        b"X.Y.Z",
        b"define __clang__ and its fellows as Clang X.Y.Z would",
    ),
    TARGET_FLAGS[0],
    TARGET_FLAGS[1],
    TARGET_FLAGS[2],
    TARGET_FLAGS[3],
    TARGET_FLAGS[4],
    Flag::new(
        b"--compartment",
        Takes::Value,
        b"NAME",
        b"the compartment the unit is compiled for (clang's -cheri-compartment), written in its ns",
    ),
    Flag::new(
        b"-fwrapv",
        Takes::Nothing,
        b"",
        b"signed arithmetic wraps (add.wrap) instead of trapping",
    ),
    Flag::new(
        b"-fno-strict-aliasing",
        Takes::Nothing,
        b"",
        b"no type-based aliasing (Cap never assumes it)",
    ),
    Flag::new(
        b"-funsigned-char",
        Takes::Nothing,
        b"",
        b"char is unsigned (u8, the RISC-V default)",
    ),
    Flag::new(b"-fsigned-char", Takes::Nothing, b"", b"char is signed (i8)"),
    Flag::new(
        b"-fshort-wchar",
        Takes::Nothing,
        b"",
        b"wchar_t is unsigned short (2 bytes) in the predefined macros",
    ),
    Flag::new(
        b"--no-prune-headers",
        Takes::Nothing,
        b"",
        b"keep unreachable declarations and types from included headers",
    ),
    cap_infer::options::FLAGS[0],
    cap_infer::options::FLAGS[1],
    cap_infer::options::FLAGS[2],
    cap_infer::options::FLAGS[3],
    cap_infer::options::FLAGS[6],
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    Parse,
    Type,
    Infer,
    Import,
    Export,
}

pub struct Options {
    pub pass: Pass,
    pub input: [u8; PATH],
    pub input_length: usize,
    pub output: [u8; PATH],
    pub output_length: usize,
    pub facts: [u8; PATH],
    pub facts_length: usize,
    pub deps_out: [u8; PATH],
    pub deps_out_length: usize,
    pub unit: u64,
    pub dialect: &'static Dialect,
    pub preprocess_only: bool,
    pub gcc: [u8; 32],
    pub gcc_length: usize,
    pub clang: [u8; 32],
    pub clang_length: usize,
    pub compartment: [u8; 64],
    pub compartment_length: usize,
    pub includes: [u8; DEFINES],
    pub includes_length: usize,
    pub first: [u8; DEFINES],
    pub first_length: usize,
    pub dump_macros: bool,
    pub keep_comments: bool,
    pub undef: bool,
    pub assembler: bool,
    pub defines: [u8; DEFINES],
    pub defines_length: usize,
    pub target: Target,
    pub wrapv: bool,
    pub strict_aliasing: bool,
    pub signed_char: bool,
    pub short_wchar: bool,
    pub prune_headers: bool,
    pub infer: cap_infer::options::Options,
    pub language: Option<bool>,
    pub std_given: bool,
}

fn keep(to: &mut [u8; PATH], length: &mut usize, v: &[u8]) -> bool {
    if v.is_empty() || v.len() > PATH {
        return false;
    }
    to[..v.len()].copy_from_slice(v);
    *length = v.len();
    true
}

impl Options {
    pub fn new() -> Options {
        Options {
            pass: Pass::Parse,
            input: [0; PATH],
            input_length: 0,
            output: [0; PATH],
            output_length: 0,
            facts: [0; PATH],
            facts_length: 0,
            deps_out: [0; PATH],
            deps_out_length: 0,
            unit: 0,
            dialect: &DIALECTS[DEFAULT],
            preprocess_only: false,
            gcc: [0; 32],
            gcc_length: 0,
            clang: [0; 32],
            clang_length: 0,
            compartment: [0; 64],
            compartment_length: 0,
            includes: [0; DEFINES],
            includes_length: 0,
            first: [0; DEFINES],
            first_length: 0,
            dump_macros: false,
            keep_comments: false,
            undef: false,
            assembler: false,
            defines: [0; DEFINES],
            defines_length: 0,
            target: Target::new(),
            wrapv: false,
            strict_aliasing: true,
            signed_char: false,
            short_wchar: false,
            prune_headers: true,
            infer: cap_infer::options::Options::new(),
            language: None,
            std_given: false,
        }
    }

    pub fn settle(&mut self, run_as_cpp: bool) -> bool {
        let cpp = match self.language {
            Some(l) => l,
            None => run_as_cpp || (self.std_given && self.dialect.cpp),
        };
        if cpp == self.dialect.cpp {
            return true;
        }
        if self.std_given {
            return false;
        }
        self.dialect = if cpp {
            &crate::cpp::dialect::DIALECTS[crate::cpp::dialect::DEFAULT]
        } else {
            &DIALECTS[DEFAULT]
        };
        true
    }

    fn line(&mut self, parts: &[&[u8]]) -> bool {
        let mut i = 0;
        while i < parts.len() {
            let p = parts[i];
            if self.defines_length + p.len() > DEFINES {
                return false;
            }
            self.defines[self.defines_length..self.defines_length + p.len()].copy_from_slice(p);
            self.defines_length += p.len();
            i += 1;
        }
        true
    }

    pub fn parse(&mut self, arguments: &Arguments) -> bool {
        let v = arguments.value();
        if arguments.is(b"-o") {
            keep(&mut self.output, &mut self.output_length, v)
        } else if arguments.is(b"--facts") {
            keep(&mut self.facts, &mut self.facts_length, v)
        } else if arguments.is(b"--deps-out") {
            keep(&mut self.deps_out, &mut self.deps_out_length, v)
        } else if arguments.is(b"--unit") {
            match parse_unit(v) {
                Some(n) => {
                    self.unit = n;
                    true
                }
                None => false,
            }
        } else if arguments.is(b"-std") {
            match Dialect::find(v) {
                Some(d) => {
                    self.dialect = d;
                    self.std_given = true;
                    true
                }
                None => false,
            }
        } else if arguments.is(b"--language") {
            self.language = match v {
                b"c" => Some(false),
                b"c++" => Some(true),
                _ => return false,
            };
            true
        } else if arguments.is(b"-E") {
            self.preprocess_only = true;
            true
        } else if arguments.is(b"-C") {
            self.keep_comments = true;
            true
        } else if arguments.is(b"-undef") {
            self.undef = true;
            true
        } else if arguments.is(b"--assembler") {
            self.assembler = true;
            true
        } else if arguments.is(b"-dM") {
            self.dump_macros = true;
            true
        } else if arguments.is(b"-include") {
            if v.is_empty() || self.first_length + v.len() + 1 > DEFINES {
                return false;
            }
            self.first[self.first_length..self.first_length + v.len()].copy_from_slice(v);
            self.first_length += v.len() + 1;
            self.first[self.first_length - 1] = 0;
            true
        } else if arguments.is(b"--compartment") {
            if v.is_empty() || v.len() > 64 {
                return false;
            }
            self.compartment[..v.len()].copy_from_slice(v);
            self.compartment_length = v.len();
            self.line(&[
                b"#define __CHERI_COMPARTMENT__ ",
                v,
                b"\n#undef __CHERIOT_COMPARTMENT__\n#define __CHERIOT_COMPARTMENT__ ",
                v,
                b"\n",
            ])
        } else if arguments.is(b"--clang-version") {
            if v.is_empty() || v.len() > 32 {
                return false;
            }
            self.clang[..v.len()].copy_from_slice(v);
            self.clang_length = v.len();
            true
        } else if arguments.is(b"--gcc-version") {
            if v.is_empty() || v.len() > 32 {
                return false;
            }
            self.gcc[..v.len()].copy_from_slice(v);
            self.gcc_length = v.len();
            true
        } else if arguments.is(b"-I") {
            if v.is_empty() || self.includes_length + v.len() + 1 > DEFINES {
                return false;
            }
            self.includes[self.includes_length..self.includes_length + v.len()].copy_from_slice(v);
            self.includes_length += v.len() + 1;
            self.includes[self.includes_length - 1] = 0;
            true
        } else if arguments.is(b"-D") {
            let mut eq = 0;
            while eq < v.len() && v[eq] != b'=' {
                eq += 1;
            }
            if eq == 0 {
                return false;
            }
            if eq == v.len() {
                self.line(&[b"#define ", v, b" 1\n"])
            } else {
                self.line(&[b"#define ", &v[..eq], b" ", &v[eq + 1..], b"\n"])
            }
        } else if arguments.is(b"-U") {
            if v.is_empty() {
                return false;
            }
            self.line(&[b"#undef ", v, b"\n"])
        } else if arguments.is(b"-fwrapv") {
            self.wrapv = true;
            true
        } else if arguments.is(b"-fno-strict-aliasing") {
            self.strict_aliasing = false;
            true
        } else if arguments.is(b"-fshort-wchar") {
            self.short_wchar = true;
            true
        } else if arguments.is(b"--no-prune-headers") {
            self.prune_headers = false;
            true
        } else if arguments.is(b"-funsigned-char") || arguments.is(b"-fsigned-char") {
            self.signed_char = arguments.is(b"-fsigned-char");
            true
        } else if let Some(f) = arguments.flag()
            && self.infer.parse(f.name, v)
        {
            true
        } else if arguments.flag().is_none() && self.input_length == 0 && v == b"parse" {
            self.pass = Pass::Parse;
            true
        } else if arguments.flag().is_none() && self.input_length == 0 && v == b"type" {
            self.pass = Pass::Type;
            true
        } else if arguments.flag().is_none() && self.input_length == 0 && v == b"infer" {
            self.pass = Pass::Infer;
            true
        } else if arguments.flag().is_none() && self.input_length == 0 && v == b"import" {
            self.pass = Pass::Import;
            true
        } else if arguments.flag().is_none() && self.input_length == 0 && v == b"export" {
            self.pass = Pass::Export;
            true
        } else if arguments.flag().is_none() && self.input_length == 0 {
            keep(&mut self.input, &mut self.input_length, v)
        } else {
            false
        }
    }
}
