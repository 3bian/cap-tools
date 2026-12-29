// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod entry;
pub mod route;

pub use entry::Entry;
pub use route::Route;

pub static COMMANDS: [Entry; 20] = [
    Entry::new(
        b"build",
        Command::Build,
        b"FILES... -o OUT",
        b"convert, check, assemble and link",
    ),
    Entry::new(
        b"cache",
        Command::Cache,
        b"info|clear|prune DIR",
        b"inspect or prune a --cache-dir",
    ),
    Entry::new(
        b"check",
        Command::Check,
        b"FILES...",
        b"convert and check; stop after cap-lisp check",
    ),
    Entry::new(
        b"convert",
        Command::Convert,
        b"--to c|c++|rust|lisp FILE",
        b"run a converter",
    ),
    Entry::new(
        b"explain",
        Command::Explain,
        b"CODE",
        b"describe a diagnostic",
    ),
    Entry::new(
        b"fmt",
        Command::Fmt,
        b"FILE",
        b"print LISP in canonical layout",
    ),
    Entry::new(
        b"help",
        Command::Help,
        b"[COMMAND]",
        b"this help, or a command's",
    ),
    Entry::new(
        b"infer",
        Command::Infer,
        b"[FLAGS] [FILE]",
        b"infer RAII, temporal and spatial safety",
    ),
    Entry::new(
        b"inspect",
        Command::Inspect,
        b"FILE",
        b"inspect ELF, .a archive, or LISP manifest",
    ),
    Entry::new(
        b"install",
        Command::Install,
        b"DIR",
        b"install every program into DIR, symlinking aliases",
    ),
    Entry::new(
        b"lint",
        Command::Lint,
        b"FILES...",
        b"check Cap LISP against the lint rules",
    ),
    Entry::new(
        b"lsp",
        Command::Lsp,
        b"[OPTIONS]",
        b"run cap-lsp: Language Server for Cap LISP",
    ),
    Entry::new(
        b"make",
        Command::Make,
        b"COMMAND PROJECT.lisp",
        b"run cap-make: build CHERIoT firmware",
    ),
    Entry::new(
        b"policy",
        Command::Policy,
        b"[OPTIONS] FILES...",
        b"audit contracts, proofs and trust boundaries",
    ),
    Entry::new(
        b"prove",
        Command::Prove,
        b"[MODE] [FLAGS] FILE",
        b"verify contracts and RV64I code via cap-kernel",
    ),
    Entry::new(
        b"query",
        Command::Query,
        b"FACTS STATEMENT",
        b"run cap-query",
    ),
    Entry::new(
        b"targets",
        Command::Targets,
        b"[TARGET]",
        b"list the targets and the emulator for each",
    ),
    Entry::new(
        b"test",
        Command::Test,
        b"ARGUMENTS",
        b"run cap-test with these arguments",
    ),
    Entry::new(b"version", Command::Version, b"", b"print the version"),
    Entry::new(
        b"watch",
        Command::Watch,
        b"FILES...",
        b"re-run check or build on file changes",
    ),
];

pub static TOOL_NAMES: [&[u8]; 23] = [
    b"as",
    b"c++",
    b"cc",
    b"compat",
    b"fmt",
    b"infer",
    b"inspect",
    b"kernel",
    b"lang-asm",
    b"lang-cc",
    b"lang-rustc",
    b"ld",
    b"lint",
    b"lisp",
    b"lsp",
    b"make",
    b"opt",
    b"policy",
    b"prove",
    b"query",
    b"riscv",
    b"rustc",
    b"test",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Build,
    Cache,
    Check,
    Convert,
    Explain,
    Fmt,
    Help,
    Infer,
    Inspect,
    Install,
    Lint,
    Lsp,
    Make,
    Policy,
    Prove,
    Query,
    Targets,
    Test,
    Version,
    Watch,
}

impl Command {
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

    pub fn route(self) -> Route {
        match self {
            Command::Build => Route::MakeDriver(b"build"),
            Command::Check => Route::MakeDriver(b"check"),
            Command::Convert => Route::MakeDriver(b"convert"),
            Command::Watch => Route::MakeDriver(b"watch"),
            Command::Cache => Route::MakeDriver(b"cache"),
            Command::Install => Route::MakeDriver(b"install"),
            Command::Explain => Route::Inspect(b"explain"),
            Command::Targets => Route::Inspect(b"targets"),
            Command::Inspect => Route::Inspect(b"inspect"),
            Command::Fmt => Route::Tool(b"cap-fmt"),
            Command::Infer => Route::Tool(b"cap-infer"),
            Command::Lint => Route::Tool(b"cap-lint"),
            Command::Lsp => Route::Tool(b"cap-lsp"),
            Command::Make => Route::Tool(b"cap-make"),
            Command::Policy => Route::Tool(b"cap-policy"),
            Command::Prove => Route::Tool(b"cap-prove"),
            Command::Query => Route::Tool(b"cap-query"),
            Command::Test => Route::Tool(b"cap-test"),
            Command::Help | Command::Version => Route::BuiltIn,
        }
    }

    pub fn summary(self) -> &'static [u8] {
        let mut i = 0;
        while i < COMMANDS.len() {
            if COMMANDS[i].command == self {
                return COMMANDS[i].help;
            }
            i += 1;
        }
        b""
    }
}
