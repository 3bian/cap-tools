// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Build,
    Check,
    Convert,
    Explain,
    Fmt,
    Help,
    Infer,
    Install,
    Lint,
    Make,
    Policy,
    Prove,
    Query,
    Targets,
    Test,
    Version,
}

pub struct Entry {
    pub name: &'static [u8],
    pub command: Command,
    pub arguments: &'static [u8],
    pub help: &'static [u8],
}

const fn entry(
    name: &'static [u8],
    command: Command,
    arguments: &'static [u8],
    help: &'static [u8],
) -> Entry {
    Entry {
        name,
        command,
        arguments,
        help,
    }
}

pub static COMMANDS: [Entry; 16] = [
    entry(
        b"build",
        Command::Build,
        b"FILES... -o OUT",
        b"convert, check, assemble and link",
    ),
    entry(
        b"check",
        Command::Check,
        b"FILES...",
        b"convert and check; stop after cap-lisp check",
    ),
    entry(
        b"convert",
        Command::Convert,
        b"--to c|c++|rust|lisp FILE",
        b"run a converter",
    ),
    entry(
        b"infer",
        Command::Infer,
        b"[FLAGS] [FILE]",
        b"infer RAII, temporal and spatial safety",
    ),
    entry(
        b"lint",
        Command::Lint,
        b"FILES...",
        b"check Cap LISP against the lint rules",
    ),
    entry(
        b"make",
        Command::Make,
        b"COMMAND PROJECT.lisp",
        b"run cap-make: build CHERIoT firmware",
    ),
    entry(
        b"policy",
        Command::Policy,
        b"[OPTIONS] FILES...",
        b"audit contracts, proofs and trust boundaries",
    ),
    entry(
        b"prove",
        Command::Prove,
        b"[MODE] [FLAGS] FILE",
        b"verify contracts and RV64I code via cap-kernel",
    ),
    entry(
        b"query",
        Command::Query,
        b"FACTS STATEMENT",
        b"run cap-query",
    ),
    entry(
        b"test",
        Command::Test,
        b"ARGUMENTS",
        b"run cap-test with these arguments",
    ),
    entry(
        b"fmt",
        Command::Fmt,
        b"FILE",
        b"print LISP in canonical layout",
    ),
    entry(
        b"targets",
        Command::Targets,
        b"",
        b"list the targets and the emulator for each",
    ),
    entry(
        b"explain",
        Command::Explain,
        b"CODE",
        b"describe a diagnostic",
    ),
    entry(
        b"help",
        Command::Help,
        b"[COMMAND]",
        b"this help, or a command's",
    ),
    entry(b"version", Command::Version, b"", b"print the version"),
    entry(
        b"install",
        Command::Install,
        b"DIR",
        b"install every program into DIR, symlinking aliases",
    ),
];

impl Command {
    pub fn parse(name: &[u8]) -> Option<Command> {
        let mut i = 0;
        while i < COMMANDS.len() {
            if COMMANDS[i].name == name {
                return Some(COMMANDS[i].command);
            }
            i += 1;
        }
        None
    }

    pub fn name(self) -> &'static [u8] {
        let mut i = 0;
        while i < COMMANDS.len() {
            if COMMANDS[i].command == self {
                return COMMANDS[i].name;
            }
            i += 1;
        }
        b""
    }

    pub fn tool_bin(self) -> Option<&'static [u8]> {
        match self {
            Command::Fmt => Some(b"cap-fmt"),
            Command::Infer => Some(b"cap-infer"),
            Command::Lint => Some(b"cap-lint"),
            Command::Make => Some(b"cap-make"),
            Command::Policy => Some(b"cap-policy"),
            Command::Prove => Some(b"cap-prove"),
            Command::Query => Some(b"cap-query"),
            Command::Test => Some(b"cap-test"),
            _ => None,
        }
    }
}

pub static TOOL_NAMES: [&[u8]; 21] = [
    b"as",
    b"cc",
    b"c++",
    b"compat",
    b"fmt",
    b"infer",
    b"kernel",
    b"lang-asm",
    b"lang-cc",
    b"lang-rustc",
    b"ld",
    b"lint",
    b"lisp",
    b"make",
    b"opt",
    b"policy",
    b"prove",
    b"query",
    b"riscv",
    b"rustc",
    b"test",
];
