// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod usage;

use cap_common::command::words::Words;
use cap_common::options::arguments::Arguments;
use cap_common::options::common::Common;
use cap_common::options::flag::Flag;
use cap_common::options::takes::Takes;
use cap_common::system::system::System;

pub use crate::options::usage::Usage;

pub static FLAGS: [Flag; 4] = [
    Flag::new(
        b"--layout",
        Takes::Nothing,
        b"",
        b"enforce 7-band layout, one public type per file, and alphabetical ordering with --rust",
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
    Flag::new(
        b"FILES",
        Takes::Position,
        b"",
        b"Cap LISP files (.lisp, .cap); Rust files with --rust",
    ),
];
pub const PATH: usize = 4096;

pub struct Options {
    pub common: Common,
    pub common_flags: Words,
    pub inputs: Words,
    pub layout: bool,
    pub lint: Words,
    pub rust: bool,
}

impl Options {
    pub fn new() -> Options {
        Options {
            common: Common::new(),
            common_flags: Words::new(),
            inputs: Words::new(),
            layout: false,
            lint: Words::new(),
            rust: false,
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
            let ok = if flag.is_empty() {
                self.inputs.add(v)
            } else if flag == b"--layout" {
                self.layout = true;
                true
            } else if flag == b"--lint" {
                self.lint.add(v)
            } else if flag == b"--rust" {
                self.rust = true;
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
