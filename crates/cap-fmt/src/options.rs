// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::words::Words;
use cap_common::options::arguments::Arguments;
use cap_common::options::common::Common;
use cap_common::options::flag::Flag;
use cap_common::options::takes::Takes;
use cap_common::system::system::System;

pub use crate::usage::Usage;

pub static FLAGS: [Flag; 5] = [
    Flag::new(b"FILE", Takes::Position, b"", b"the LISP file to lay out"),
    Flag::new(
        b"--clojure",
        Takes::Nothing,
        b"",
        b"normalize tokens to Clojure-parseable syntax",
    ),
    Flag::new(
        b"--in-place",
        Takes::Nothing,
        b"",
        b"rewrite FILE in place when formatting changes it",
    ),
    Flag::new(
        b"--pretty",
        Takes::Nothing,
        b"",
        b"flatten lets, simplify begins and duplicate locs",
    ),
    Flag::new(
        b"-o",
        Takes::Value,
        b"FILE",
        b"write to FILE (default standard output)",
    ),
];
pub const PATH: usize = 4096;

pub struct Options {
    pub common: Common,
    pub inputs: Words,
    pub output: [u8; PATH],
    pub output_length: usize,
    pub pretty: bool,
    pub clojure: bool,
    pub in_place: bool,
}

impl Options {
    pub fn new() -> Options {
        Options {
            common: Common::new(),
            inputs: Words::new(),
            output: [0; PATH],
            output_length: 0,
            pretty: false,
            clojure: false,
            in_place: false,
        }
    }

    pub fn output(&self) -> &[u8] {
        &self.output[..self.output_length]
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
            } else if flag == b"-o" {
                match keep(&mut self.output, v) {
                    Some(n) => {
                        self.output_length = n;
                        true
                    }
                    None => false,
                }
            } else if flag == b"--pretty" {
                self.pretty = true;
                true
            } else if flag == b"--clojure" {
                self.clojure = true;
                true
            } else if flag == b"--in-place" {
                self.in_place = true;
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

fn keep(to: &mut [u8; PATH], from: &[u8]) -> Option<usize> {
    if from.is_empty() || from.len() > PATH {
        return None;
    }
    to[..from.len()].copy_from_slice(from);
    Some(from.len())
}
