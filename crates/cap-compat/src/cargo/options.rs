// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::tool::Tool as Runner;
use cap_common::report::color::Color;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_make::cargo::request::Request;
use cap_make::cargo::verb::Verb;
use cap_make::cargo::workspace::Workspace;
use crate::flags::{Flag, Flags, Refusal, refuse, write_help_colored};
use crate::gcc::options::{Value, value};
use crate::style::Style;
use crate::tool::Tool;
use crate::words::Words;

const ALL_FEATURES: u8 = 10;
const BIN: u8 = 5;

const CARGO_HELP_1: &[u8] = b"\
Cap's Cargo-compatible build driver (path dependencies only)

Usage: cap-compat-cargo [OPTIONS] [COMMAND]

Options:
  -V, --version            Print compatibility version banner
  -v, --verbose            Enable verbose output
  -q, --quiet              Suppress progress messages
  --color <WHEN>           Diagnostic colour mode: auto, always, never
  --frozen                 Accepted offline compatibility flag
  --locked                 Accepted lockfile compatibility flag
  --offline                Run without network access
  --config <KEY=VALUE>     Override a build config setting
  -h, --help               Show this usage summary
";

const CARGO_HELP_2: &[u8] = b"\n\
Commands:
  build, b                 Build workspace or package targets with Cap
  check, c                 Type-check and verify targets with Cap
  clean                    Delete the target build directory
  clippy                   Run Cap static checks on targets
  fmt                      Format source files via rustfmt
  help                     Show help for a command
  locate-project           Print Cargo.toml path as JSON
  metadata                 Print workspace package metadata as JSON
  pkgid                    Print a package identifier string
  run, r                   Build and execute a package binary
  rustc                    Build a target with extra compiler flags
  test, t                  Build and run package tests
  tree                     Print local path dependency tree
  verify-project           Validate Cargo.toml manifest
  version                  Print compatibility version banner

Run 'cap-compat-cargo help <command>' for command options.
";

const COLOR: u8 = 22;
const FEATURES: u8 = 8;

pub static FLAGS: [Flag; 54] = [
    Flag::new(b"--all", Style::Single, WORKSPACE),
    Flag::new(b"--all-features", Style::Single, ALL_FEATURES),
    Flag::new(b"--all-targets", Style::Single, NOTHING),
    Flag::new(b"--bin", Style::Separate, BIN),
    Flag::new(b"--bin=", Style::Joined, BIN),
    Flag::new(b"--bins", Style::Single, NOTHING),
    Flag::new(b"--color", Style::Separate, COLOR),
    Flag::new(b"--color=", Style::Joined, COLOR),
    Flag::new(b"--config", Style::Separate, NOTHING),
    Flag::new(b"--config=", Style::Joined, NOTHING),
    Flag::new(b"--example", Style::Separate, NOTHING),
    Flag::new(b"--example=", Style::Joined, NOTHING),
    Flag::new(b"--examples", Style::Single, NOTHING),
    Flag::new(b"--features", Style::Separate, FEATURES),
    Flag::new(b"--features=", Style::Joined, FEATURES),
    Flag::new(b"--frozen", Style::Single, NOTHING),
    Flag::new(b"--help", Style::Single, HELP),
    Flag::new(b"--jobs", Style::Separate, NOTHING),
    Flag::new(b"--jobs=", Style::Joined, NOTHING),
    Flag::new(b"--keep-going", Style::Single, NOTHING),
    Flag::new(b"--lib", Style::Single, LIB),
    Flag::new(b"--locked", Style::Single, NOTHING),
    Flag::new(b"--manifest-path", Style::Separate, MANIFEST),
    Flag::new(b"--manifest-path=", Style::Joined, MANIFEST),
    Flag::new(b"--message-format", Style::Separate, MESSAGE_FORMAT),
    Flag::new(b"--message-format=", Style::Joined, MESSAGE_FORMAT),
    Flag::new(b"--no-default-features", Style::Single, NO_DEFAULT),
    Flag::new(b"--no-run", Style::Single, NO_RUN),
    Flag::new(b"--offline", Style::Single, NOTHING),
    Flag::new(b"--package", Style::Separate, PACKAGE),
    Flag::new(b"--package=", Style::Joined, PACKAGE),
    Flag::new(b"--print", Style::Single, PRINT),
    Flag::new(b"--profile", Style::Separate, PROFILE),
    Flag::new(b"--profile=", Style::Joined, PROFILE),
    Flag::new(b"--quiet", Style::Single, QUIET),
    Flag::new(b"--release", Style::Single, RELEASE),
    Flag::new(b"--target", Style::Separate, TARGET),
    Flag::new(b"--target-dir", Style::Separate, TARGET_DIR),
    Flag::new(b"--target-dir=", Style::Joined, TARGET_DIR),
    Flag::new(b"--target=", Style::Joined, TARGET),
    Flag::new(b"--test", Style::Separate, NOTHING),
    Flag::new(b"--test=", Style::Joined, NOTHING),
    Flag::new(b"--tests", Style::Single, NOTHING),
    Flag::new(b"--verbose", Style::Single, VERBOSE),
    Flag::new(b"--version", Style::Single, VERSION),
    Flag::new(b"--workspace", Style::Single, WORKSPACE),
    Flag::new(b"-F", Style::Separate, FEATURES),
    Flag::new(b"-V", Style::Single, VERSION),
    Flag::new(b"-h", Style::Single, HELP),
    Flag::new(b"-j", Style::Separate, NOTHING),
    Flag::new(b"-p", Style::Separate, PACKAGE),
    Flag::new(b"-q", Style::Single, QUIET),
    Flag::new(b"-r", Style::Single, RELEASE),
    Flag::new(b"-v", Style::Single, VERBOSE),
];

const HELP: u8 = 18;
const LIB: u8 = 6;
const MANIFEST: u8 = 11;
const MANY: usize = 32;
const MESSAGE_FORMAT: u8 = 19;
const NOTHING: u8 = 15;
const NO_DEFAULT: u8 = 9;
const NO_RUN: u8 = 21;
const PACKAGE: u8 = 3;
const PRINT: u8 = 16;
const PROFILE: u8 = 20;
const QUIET: u8 = 13;
const RELEASE: u8 = 1;
const TARGET: u8 = 2;
const TARGET_DIR: u8 = 12;
const VERBOSE: u8 = 14;
const VERSION: u8 = 17;
const WORKSPACE: u8 = 4;

struct Options {
    all_features: bool,
    bin: Option<Value>,
    color: Color,
    feature_count: usize,
    features: [Value; MANY],
    filter: Option<usize>,
    help: bool,
    lib_only: bool,
    manifest: Option<Value>,
    message_format: Option<Value>,
    no_default: bool,
    no_run: bool,
    package_count: usize,
    packages: [Value; MANY],
    print: bool,
    quiet: bool,
    release: bool,
    rest: Option<usize>,
    target: Option<Value>,
    target_dir: Option<Value>,
    verb: Option<Verb>,
    verbose: bool,
    version: bool,
    workspace: bool,
}

impl Options {
    fn new() -> Options {
        Options {
            all_features: false,
            bin: None,
            color: Color::Automatic,
            feature_count: 0,
            features: [(0, 0); MANY],
            filter: None,
            help: false,
            lib_only: false,
            manifest: None,
            message_format: None,
            no_default: false,
            no_run: false,
            package_count: 0,
            packages: [(0, 0); MANY],
            print: false,
            quiet: false,
            release: false,
            rest: None,
            target: None,
            target_dir: None,
            verb: None,
            verbose: false,
            version: false,
            workspace: false,
        }
    }

    fn parse(&mut self, line: &Words) -> Result<(), Refusal> {
        let flags = Flags::new(&FLAGS);
        let mut i = 0;
        while i < line.count() {
            let a = line.get(i);
            let here = i;
            i += 1;
            if a == b"--" {
                if i < line.count() {
                    self.rest = Some(i);
                }
                return Ok(());
            }
            if a.is_empty() || a[0] != b'-' {
                if self.verb.is_none() {
                    self.verb = match Verb::parse(a) {
                        Some(v) => Some(v),
                        None => {
                            return Err(Refusal {
                                argument: here,
                                reason: b"unsupported cargo subcommand",
                            });
                        }
                    };
                    continue;
                }
                if (self.verb == Some(Verb::Test)
                    || self.verb == Some(Verb::Help)
                    || self.verb == Some(Verb::Pkgid))
                    && self.filter.is_none()
                {
                    self.filter = Some(here);
                    continue;
                }
                return Err(Refusal {
                    argument: here,
                    reason: b"an argument the command does not take",
                });
            }
            let f = match flags.find(a) {
                Some(f) => f,
                None => {
                    return Err(Refusal {
                        argument: here,
                        reason: b"",
                    });
                }
            };
            let mut at: Value = (here, f.at);
            if f.next {
                if i == line.count() {
                    return Err(Refusal {
                        argument: here,
                        reason: b"a value is missing",
                    });
                }
                at = (i, 0);
                i += 1;
            }
            let full = Refusal {
                argument: here,
                reason: b"too many of this flag",
            };
            match f.flag.id {
                RELEASE => self.release = true,
                TARGET => self.target = Some(at),
                PACKAGE => {
                    if self.package_count == MANY {
                        return Err(full);
                    }
                    self.packages[self.package_count] = at;
                    self.package_count += 1;
                }
                WORKSPACE => self.workspace = true,
                BIN => self.bin = Some(at),
                LIB => self.lib_only = true,
                FEATURES => {
                    if self.feature_count == MANY {
                        return Err(full);
                    }
                    self.features[self.feature_count] = at;
                    self.feature_count += 1;
                }
                NO_DEFAULT => self.no_default = true,
                ALL_FEATURES => self.all_features = true,
                MANIFEST => self.manifest = Some(at),
                TARGET_DIR => self.target_dir = Some(at),
                MESSAGE_FORMAT => self.message_format = Some(at),
                PROFILE => {
                    let p = value(line, at);
                    if p == b"release" || p == b"bench" {
                        self.release = true;
                    }
                }
                NO_RUN => self.no_run = true,
                QUIET => self.quiet = true,
                VERBOSE => self.verbose = true,
                PRINT => self.print = true,
                HELP => self.help = true,
                COLOR => match Color::parse(value(line, at)) {
                    Some(c) => self.color = c,
                    None => {
                        return Err(Refusal {
                            argument: here,
                            reason: b"--color takes auto, always or never",
                        });
                    }
                },
                VERSION => self.version = true,
                _ => {}
            }
        }
        Ok(())
    }

    fn to_request(&self, line: &Words, verb: Verb) -> Request {
        let mut req = Request::new(verb);
        req.all_features = self.all_features;
        req.color = self.color;
        req.lib_only = self.lib_only;
        req.no_default = self.no_default;
        req.no_run = self.no_run;
        req.print = self.print;
        req.quiet = self.quiet;
        req.release = self.release;
        req.verbose = self.verbose;
        req.workspace = self.workspace;
        if let Some(v) = self.bin {
            let _ = req.set_bin(value(line, v));
        }
        if let Some(idx) = self.filter {
            let _ = req.set_filter(line.get(idx));
        }
        if let Some(v) = self.manifest {
            let _ = req.set_manifest(value(line, v));
        }
        if let Some(v) = self.message_format {
            let _ = req.set_message_format(value(line, v));
        }
        if let Some(v) = self.target {
            let _ = req.set_target(value(line, v));
        }
        if let Some(v) = self.target_dir {
            let _ = req.set_target_dir(value(line, v));
        }
        let mut i = 0;
        while i < self.package_count {
            let _ = req.packages.add(value(line, self.packages[i]));
            i += 1;
        }
        i = 0;
        while i < self.feature_count {
            let _ = req.features.add(value(line, self.features[i]));
            i += 1;
        }
        if let Some(r) = self.rest {
            let mut k = r;
            while k < line.count() {
                let _ = req.extra_args.add(line.get(k));
                k += 1;
            }
        }
        req
    }
}

fn error(system: &mut System, parts: &[&[u8]]) -> i32 {
    let _ = system.write(File::ERROR, b"cap-compat-cargo: error: ");
    let mut k = 0;
    while k < parts.len() {
        let _ = system.write(File::ERROR, parts[k]);
        k += 1;
    }
    let _ = system.write(File::ERROR, b"\n");
    1
}

pub fn run(system: &mut System, line: &Words, directory: &[u8]) -> i32 {
    let mut o = Options::new();
    if let Err(r) = o.parse(line) {
        return refuse(system, Tool::Cargo, line, &r);
    }
    if o.help {
        match o.verb {
            Some(v) => write_subcommand_help(system, o.color, v),
            None => write_cargo_help(system, o.color),
        }
        return 0;
    }
    if o.version || o.verb == Some(Verb::Version) {
        let _ = system.write(
            File::OUTPUT,
            b"cargo 1.85.0 (cap-compat-cargo, Cap toolchain, path dependencies only)\n",
        );
        return 0;
    }
    if o.verb == Some(Verb::Help) {
        if let Some(idx) = o.filter {
            match Verb::parse(line.get(idx)) {
                Some(v) => {
                    write_subcommand_help(system, o.color, v);
                    return 0;
                }
                None => return error(system, &[b"no such subcommand: `", line.get(idx), b"`"]),
            }
        }
        write_cargo_help(system, o.color);
        return 0;
    }
    let verb = match o.verb {
        Some(v) => v,
        None => {
            return error(
                system,
                &[b"give a command: build, check, test, run, clean, clippy, fmt, locate-project, verify-project, metadata, pkgid, tree, rustc, version or help"],
            );
        }
    };
    let runner = match Runner::from_directory(directory, b"cap-compat-cargo") {
        Some(r) => r,
        None => return error(system, &[b"the tool directory path is too long"]),
    };
    let req = o.to_request(line, verb);
    Workspace::run(system, &req, &runner)
}

fn write_cargo_help(system: &mut System, color: Color) {
    write_help_colored(system, color, CARGO_HELP_1);
    write_help_colored(system, color, CARGO_HELP_2);
}

fn write_subcommand_help(system: &mut System, color: Color, verb: Verb) {
    let text: &[u8] = match verb {
        Verb::Build => {
            b"\
Build a local package and its path dependencies with Cap

Usage: cap-compat-cargo build [OPTIONS]

Options:
  -p, --package <SPEC>     Select package to build
  --workspace, --all       Build every workspace member
  --lib                    Build library target only
  --bin <NAME>, --bins     Build named binary or all binaries
  --example <NAME>         Build named example (--examples)
  --test <NAME>, --tests   Build named test target
  --all-targets            Build all targets
  -r, --release            Use release optimisation profile
  --profile <NAME>         Select build profile
  -F, --features <FEAT>    Enable comma- or space-separated features
  --all-features           Enable all declared features
  --no-default-features    Disable the default feature set
  --target <TRIPLE>        Target triple to compile for
  --target-dir <DIR>       Build output directory
  --manifest-path <PATH>   Path to Cargo.toml
  --message-format <FMT>   Diagnostic format
  --keep-going             Continue building other targets after an error
  -j, --jobs <N>           Parallel job count
  --print                  Show translated Cap commands without executing
  -h, --help               Show this usage summary
"
        }
        Verb::Check | Verb::Clippy => {
            b"\
Check a local package and its path dependencies with Cap

Usage: cap-compat-cargo check [OPTIONS]

Options:
  -p, --package <SPEC>     Select package to check
  --workspace, --all       Check every workspace member
  --lib                    Check library target only
  --bin <NAME>, --bins     Check named binary or all binaries
  --all-targets            Check all targets
  -r, --release            Check with release profile
  --profile <NAME>         Select build profile
  -F, --features <FEAT>    Enable comma- or space-separated features
  --all-features           Enable all declared features
  --no-default-features    Disable the default feature set
  --target <TRIPLE>        Target triple to check for
  --target-dir <DIR>       Build output directory
  --manifest-path <PATH>   Path to Cargo.toml
  --print                  Show translated Cap commands without executing
  -h, --help               Show this usage summary
"
        }
        Verb::Test => {
            b"\
Build and run unit and integration tests for a local package

Usage: cap-compat-cargo test [OPTIONS] [TESTNAME] [-- [ARGS]...]

Options:
  --no-run                 Build tests without running them
  -p, --package <SPEC>     Select package to test
  --workspace, --all       Test every workspace member
  --lib                    Test library target only
  --bin <NAME>, --bins     Test named binary
  --test <NAME>, --tests   Test named integration test
  -r, --release            Build tests in release mode
  --target <TRIPLE>        Target triple to build for
  --target-dir <DIR>       Build output directory
  --manifest-path <PATH>   Path to Cargo.toml
  --print                  Show translated Cap commands without executing
  -h, --help               Show this usage summary
"
        }
        Verb::Run => {
            b"\
Build and execute a binary target in the local package

Usage: cap-compat-cargo run [OPTIONS] [-- [ARGS]...]

Options:
  -p, --package <SPEC>     Select package containing the binary
  --bin <NAME>             Binary target name
  -r, --release            Build in release mode
  --target <TRIPLE>        Target triple to build for
  --target-dir <DIR>       Build output directory
  --manifest-path <PATH>   Path to Cargo.toml
  --print                  Show translated Cap commands without executing
  -h, --help               Show this usage summary
"
        }
        Verb::Clean => {
            b"\
Delete build artifacts under the target directory

Usage: cap-compat-cargo clean [OPTIONS]

Options:
  -r, --release            Clean release artifacts
  --profile <NAME>         Clean artifacts for profile NAME
  --target <TRIPLE>        Clean artifacts for target triple
  --target-dir <DIR>       Build output directory
  --manifest-path <PATH>   Path to Cargo.toml
  --print                  Show clean action without deleting files
  -h, --help               Show this usage summary
"
        }
        Verb::Fmt => {
            b"\
Format package Rust sources via rustfmt

Usage: cap-compat-cargo fmt [OPTIONS] [-- [ARGS]...]

Options:
  -p, --package <SPEC>     Select package to format
  --all, --workspace       Format every workspace member
  --manifest-path <PATH>   Path to Cargo.toml
  -h, --help               Show this usage summary
"
        }
        Verb::LocateProject => {
            b"\
Print the resolved Cargo.toml path

Usage: cap-compat-cargo locate-project [OPTIONS]

Options:
  --manifest-path <PATH>   Path to Cargo.toml
  --message-format <FMT>   Output format (json or plain)
  -h, --help               Show this usage summary
"
        }
        Verb::VerifyProject => {
            b"\
Validate the Cargo.toml manifest

Usage: cap-compat-cargo verify-project [OPTIONS]

Options:
  --manifest-path <PATH>   Path to Cargo.toml
  -h, --help               Show this usage summary
"
        }
        Verb::Metadata => {
            b"\
Print resolved local workspace metadata as JSON

Usage: cap-compat-cargo metadata [OPTIONS]

Options:
  --manifest-path <PATH>   Path to Cargo.toml
  --target-dir <DIR>       Build output directory
  -h, --help               Show this usage summary
"
        }
        Verb::Pkgid => {
            b"\
Print a package identifier string

Usage: cap-compat-cargo pkgid [OPTIONS] [SPEC]

Options:
  -p, --package <SPEC>     Select package for pkgid
  --manifest-path <PATH>   Path to Cargo.toml
  -h, --help               Show this usage summary
"
        }
        Verb::Tree => {
            b"\
Print the local path dependency tree

Usage: cap-compat-cargo tree [OPTIONS]

Options:
  -p, --package <SPEC>     Root package for tree output
  --workspace, --all       Show trees for every workspace member
  --manifest-path <PATH>   Path to Cargo.toml
  -h, --help               Show this usage summary
"
        }
        Verb::Rustc => {
            b"\
Build a target with extra compiler options

Usage: cap-compat-cargo rustc [OPTIONS] [-- [ARGS]...]

Options:
  -p, --package <SPEC>     Select package to build
  --lib                    Build library target only
  --bin <NAME>             Build named binary
  -r, --release            Build in release mode
  --target <TRIPLE>        Target triple to compile for
  --manifest-path <PATH>   Path to Cargo.toml
  --print                  Show translated Cap commands without executing
  -h, --help               Show this usage summary
"
        }
        Verb::Version => b"Print compatibility version banner\n\nUsage: cap-compat-cargo version\n",
        Verb::Help => {
            write_cargo_help(system, color);
            return;
        }
    };
    write_help_colored(system, color, text);
}
