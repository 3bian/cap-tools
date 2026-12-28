// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::words::Words;
use cap_common::options::arguments::Arguments;
use cap_common::options::common::Common;
use cap_common::options::flag::Flag;
use cap_common::options::takes::Takes;
use cap_common::system::system::System;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Explain,
    Targets,
    Inspect,
}

impl Command {
    pub fn parse(name: &[u8]) -> Option<Command> {
        if name == b"explain" {
            Some(Command::Explain)
        } else if name == b"targets" {
            Some(Command::Targets)
        } else if name == b"inspect" {
            Some(Command::Inspect)
        } else {
            None
        }
    }
}

pub static TOP_FLAGS: [Flag; 2] = [
    Flag::new(
        b"COMMAND",
        Takes::Position,
        b"",
        b"explain | targets | inspect",
    ),
    Flag::new(
        b"ARG",
        Takes::Position,
        b"",
        b"code, target name, or file to inspect",
    ),
];

pub static EXPLAIN_FLAGS: [Flag; 1] = [Flag::new(
    b"CODE",
    Takes::Position,
    b"",
    b"a diagnostic code, such as L002",
)];

pub static TARGETS_FLAGS: [Flag; 1] = [Flag::new(
    b"TARGET",
    Takes::Position,
    b"",
    b"optional target ISA string to validate",
)];

pub static INSPECT_FLAGS: [Flag; 1] = [Flag::new(
    b"FILE",
    Takes::Position,
    b"",
    b"ELF, .a archive, .build.lisp, or .verdict.axioms",
)];

pub fn table(command: Command) -> (&'static [Flag], &'static [u8], &'static [u8]) {
    match command {
        Command::Explain => (
            &EXPLAIN_FLAGS,
            b"cap-inspect explain",
            b"Describe a diagnostic code.",
        ),
        Command::Targets => (
            &TARGETS_FLAGS,
            b"cap-inspect targets",
            b"List the targets: capabilities, pointers and emulator (design D23).",
        ),
        Command::Inspect => (
            &INSPECT_FLAGS,
            b"cap-inspect inspect",
            b"Inspect ELF objects, .a archives, .build.lisp, and .verdict.axioms.",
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
    pub command: Option<Command>,
    pub args: Words,
}

impl Options {
    pub fn new() -> Options {
        Options {
            common: Common::new(),
            command: None,
            args: Words::new(),
        }
    }

    #[allow(clippy::result_large_err)]
    pub fn parse(&mut self, system: &mut System, arguments: &mut Arguments) -> Result<(), Usage> {
        let mut took_command = false;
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
            if flag.is_empty() {
                if !took_command {
                    took_command = true;
                    match Command::parse(v) {
                        Some(c) => self.command = Some(c),
                        None => {
                            return Err(Usage::new(
                                b"C002",
                                &[
                                    b"unknown cap-inspect command `",
                                    v,
                                    b"` (use explain, targets, or inspect)",
                                ],
                            ));
                        }
                    }
                } else if !self.args.add(v) {
                    return Err(Usage::new(b"C002", &[v]));
                }
            } else {
                return Err(Usage::new(b"C002", &[flag, b" ", v]));
            }
        }
    }
}
