// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod driver_command;
pub mod options;
pub mod usage;

use cap_common::command::commands::Commands;
pub use cap_common::command::tool::{PATH, Tool};
use cap_common::command::words::Words;
use cap_common::language::Language;
use cap_common::options::arguments::Arguments;
use cap_common::options::common::Common;
use cap_common::options::flag::Flag;
use cap_common::options::takes::Takes;
use cap_common::report::codes::Codes;
use cap_common::report::diagnostic::Diagnostic;
use cap_common::report::reporter::Reporter;
use cap_common::report::severity::Severity;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::target::target::TARGET_FLAGS;
pub use driver_command::DriverCommand;
pub use options::Options;
pub use usage::Usage;

pub static BUILD_FLAGS: [Flag; 27] = [
    Flag::new(
        b"FILES",
        Takes::Position,
        b"",
        b"sources, assembly and objects, by extension (cap help)",
    ),
    Flag::new(
        b"--build-dir",
        Takes::Value,
        b"DIR",
        b"keep intermediate LISP in DIR (default .cap-build)",
    ),
    Flag::new(
        b"--cache-dir",
        Takes::Value,
        b"DIR",
        b"cache interfaces, checks and objects in DIR",
    ),
    Flag::new(
        b"--cfg",
        Takes::Value,
        b"NAME[=\"VALUE\"]",
        b"set a #[cfg] name for the crate; repeatable",
    ),
    Flag::new(
        b"--contracts",
        Takes::Value,
        b"FILE",
        b"contracts for the converters; repeatable",
    ),
    Flag::new(
        b"--crate-name",
        Takes::Value,
        b"NAME",
        b"the crate's name (default the root file's stem)",
    ),
    Flag::new(
        b"--crate-type",
        Takes::Value,
        b"bin|lib",
        b"build one Rust file as a crate root with its `mod` files",
    ),
    Flag::new(
        b"--defer-cross-tu-warnings",
        Takes::Nothing,
        b"",
        b"defer unproven external-callee warnings to Stage 5",
    ),
    Flag::new(
        b"--dep-info",
        Takes::Value,
        b"FILE",
        b"write the crate's files as a Makefile rule, OUT: FILES",
    ),
    Flag::new(
        b"--edition",
        Takes::Value,
        b"2021|2024",
        b"the crate's Rust edition (default 2024)",
    ),
    Flag::new(
        b"--emit-signatures",
        Takes::Value,
        b"FILE",
        b"write the one C or C++ file's signatures to FILE",
    ),
    Flag::new(
        b"--extern",
        Takes::Value,
        b"NAME=PATH",
        b"a library crate built by cap (PATH.rlib); repeatable",
    ),
    Flag::new(
        b"--facts",
        Takes::Value,
        b"FILE",
        b"write the compilation and every unit's facts to FILE",
    ),
    Flag::new(
        b"--ignore-raii",
        Takes::Nothing,
        b"",
        b"allow unproven RAII ownership even under --strict",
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
        b"--no-cache",
        Takes::Nothing,
        b"",
        b"ignore --cache-dir and force a full rebuild",
    ),
    Flag::new(
        b"--release",
        Takes::Nothing,
        b"",
        b"run cap-opt on each unit's LISP and assembly",
    ),
    Flag::new(
        b"--strict-safety",
        Takes::Nothing,
        b"",
        b"treat unproven RAII, temporal and spatial as errors",
    ),
    Flag::new(
        b"--test",
        Takes::Nothing,
        b"",
        b"build one test program per #[test] function",
    ),
    Flag::new(
        b"--watch",
        Takes::Nothing,
        b"",
        b"re-run on input file changes",
    ),
    Flag::new(
        b"-o",
        Takes::Value,
        b"FILE",
        b"the program to write (default a.out)",
    ),
    TARGET_FLAGS[0],
    TARGET_FLAGS[1],
    TARGET_FLAGS[2],
    TARGET_FLAGS[3],
    TARGET_FLAGS[4],
];

pub static CACHE_FLAGS: [Flag; 2] = [
    Flag::new(
        b"ACTION",
        Takes::Position,
        b"",
        b"info | clear | prune",
    ),
    Flag::new(
        b"DIR",
        Takes::Position,
        b"",
        b"the cache directory",
    ),
];

pub static CHECK_FLAGS: [Flag; 26] = [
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
    BUILD_FLAGS[20],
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

pub static INSTALL_FLAGS: [Flag; 1] = [Flag::new(
    b"DIR",
    Takes::Position,
    b"",
    b"the folder to install the programs into",
)];

fn flag_name(arg: &[u8]) -> &[u8] {
    let mut i = 0;
    while i < arg.len() && arg[i] != b'=' {
        i += 1;
    }
    &arg[..i]
}

fn flag_takes_value(flag: &[u8]) -> bool {
    flag == b"--build-dir"
        || flag == b"--cache-dir"
        || flag == b"--color"
        || flag == b"--message-format"
        || flag == b"--temp-dir"
        || flag == b"--window-pages"
        || flag == b"--board"
        || flag == b"--sdk"
        || flag == b"--firmware"
        || flag == b"--mode"
        || flag == b"--overlay"
        || flag == b"--output-dir"
        || flag == b"--jobs"
        || flag == b"--compartment"
        || flag == b"--output"
        || flag == b"--emit-lisp-stage"
        || flag == b"--emit-lisp-dir"
}

pub fn format_clojure_in_place(system: &mut System, tool: &Tool, path: &[u8]) -> bool {
    let mut c = Commands::new();
    c.runner = b"cap";
    c.add(b"cap-fmt");
    c.arg(b"--clojure");
    c.arg(b"--in-place");
    c.arg(path);
    tool.run_commands(system, &c) == 0
}

fn is_driver_only_flag(flag: &[u8]) -> bool {
    flag == b"-o"
        || flag == b"--target"
        || flag == b"--abi"
        || flag == b"--code-model"
        || flag == b"--allow-draft"
        || flag == b"--environment"
        || flag == b"--release"
        || flag == b"--facts"
        || flag == b"--ignore-spatial"
        || flag == b"--ignore-temporal"
        || flag == b"--ignore-raii"
        || flag == b"--strict-safety"
        || flag == b"--defer-cross-tu-warnings"
        || flag == b"--contracts"
        || flag == b"--emit-signatures"
        || flag == b"--crate-type"
        || flag == b"--crate-name"
        || flag == b"--edition"
        || flag == b"--cfg"
        || flag == b"--extern"
        || flag == b"--test"
        || flag == b"--dep-info"
        || flag == b"--watch"
        || flag == b"--only"
        || flag == b"--cheri"
        || flag == b"--pointers"
}

fn is_project_only_flag(flag: &[u8]) -> bool {
    flag == b"--board"
        || flag == b"--sdk"
        || flag == b"--firmware"
        || flag == b"--mode"
        || flag == b"--overlay"
        || flag == b"--output-dir"
        || flag == b"--jobs"
        || flag == b"--compartment"
        || flag == b"--output"
        || flag == b"--dry-run"
        || flag == b"--help-forms"
        || flag == b"--emit-lisp"
        || flag == b"--emit-lisp-stage"
        || flag == b"--emit-lisp-dir"
}

fn is_source_or_object(path: &[u8]) -> bool {
    match Language::parse(path) {
        Some(Language::Lisp) => {
            // `.cap` is unambiguously a CAP LISP source; `.lisp` might be project.lisp.
            path.len() >= 4 && &path[path.len() - 4..] == b".cap"
        }
        Some(_) => true,
        None => false,
    }
}

fn looks_like_driver_build_or_check(system: &System) -> bool {
    let mut arg = [0u8; PATH];
    let mut positionals = 0usize;
    let mut any_non_project_input = false;
    let mut i = 2usize;
    while let Some(n) = system.arguments(i, &mut arg) {
        let len = n.min(PATH);
        let a = &arg[..len];
        if a.starts_with(b"-") && a.len() > 1 {
            let f = flag_name(a);
            if is_driver_only_flag(f) {
                return true;
            }
            if is_project_only_flag(f) {
                return false;
            }
            if flag_takes_value(f) && f.len() == a.len() {
                i += 2;
                continue;
            }
        } else {
            positionals += 1;
            if is_source_or_object(a) {
                any_non_project_input = true;
            }
        }
        i += 1;
    }
    any_non_project_input || positionals > 1
}

pub fn problem(system: &mut System, common: &Common, code: &[u8], parts: &[&[u8]]) {
    let mut detail = [0u8; 1024];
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
    report(system, common, code, &detail[..n]);
}

pub fn report(system: &mut System, common: &Common, code: &[u8], detail: &[u8]) {
    let directory = common.temp_dir(b".");
    let codes = match Codes::new(system, directory) {
        Ok(c) => c,
        Err(_) => {
            let _ = system.write(File::ERROR, b"cap-make: error ");
            let _ = system.write(File::ERROR, code);
            let _ = system.write(File::ERROR, b": ");
            let _ = system.write(File::ERROR, detail);
            let _ = system.write(File::ERROR, b"\n");
            return;
        }
    };
    let mut reporter = Reporter::new(system, File::ERROR, common.format, common.color);
    if let Some(mut d) = Diagnostic::bare(&codes, Severity::Error, code) {
        d.detail(detail);
        reporter.report(system, &d, b"");
    }
}

pub fn run_all(system: &mut System, tool: &Tool, c: &Commands) -> i32 {
    tool.run_commands(system, c)
}

fn run_command(system: &mut System, command: DriverCommand) -> i32 {
    let (flags, program, summary) = table(command);
    let mut arguments = Arguments::new(program, summary, flags);
    let mut o = Options::new(command);
    if let Err(u) = o.parse(system, &mut arguments) {
        report(system, &o.common, u.code, u.text());
        return 2;
    }
    if o.common.help {
        arguments.set_color(o.common.color);
        arguments.help(system, File::OUTPUT);
        return 0;
    }
    if o.common.version {
        let _ = system.write(File::OUTPUT, b"cap ");
        let _ = system.write(File::OUTPUT, crate::VERSION);
        let _ = system.write(File::OUTPUT, b"\n");
        return 0;
    }
    if o.common.help_lisp {
        arguments.help_lisp(system, File::OUTPUT);
        return 0;
    }
    let tool = match Tool::find_as(system, b"cap-make") {
        Some(t) => t,
        None => {
            let _ = system.write(
                File::ERROR,
                b"cap-make: cannot tell which folder it was run from\n",
            );
            return 1;
        }
    };
    if command == DriverCommand::Build
        || command == DriverCommand::Check
        || command == DriverCommand::Convert
        || command == DriverCommand::Watch
    {
        let mut directory = [0u8; PATH];
        let temp = o.common.temp_dir(b".");
        let dn = if temp.len() > PATH { PATH } else { temp.len() };
        directory[..dn].copy_from_slice(&temp[..dn]);
        if let Err(p) = o.target.check(system, &directory[..dn]) {
            report(system, &o.common, p.code, p.text());
            return 2;
        }
    }
    match command {
        DriverCommand::Watch => {
            let link = o.output_length > 0;
            crate::watch::run(system, &o, &tool, link)
        }
        DriverCommand::Build | DriverCommand::Check if o.watch => {
            crate::watch::run(system, &o, &tool, command == DriverCommand::Build)
        }
        DriverCommand::Build | DriverCommand::Check if o.crate_type_length > 0 => {
            crate::rust_crate::run(system, &o, &tool, command == DriverCommand::Build)
        }
        DriverCommand::Build => crate::driver_build::run(system, &o, &tool, true),
        DriverCommand::Check => crate::driver_build::run(system, &o, &tool, false),
        DriverCommand::Convert => crate::convert::run(system, &o, &tool),
        DriverCommand::Cache => crate::cache::run_command(system, &o),
        DriverCommand::Install => crate::install::run(system, &o, &tool),
    }
}

fn strip_driver_prefix(system: &mut System) -> bool {
    let mut words = Words::new();
    let mut arg = [0u8; PATH];
    let mut i = 0usize;
    while let Some(n) = system.arguments(i, &mut arg) {
        if i != 1 {
            let len = n.min(PATH);
            if !words.add(&arg[..len]) {
                return false;
            }
        }
        i += 1;
    }
    let mut list: [&[u8]; 1024] = [b""; 1024];
    let count = words.count();
    let mut k = 0;
    while k < count && k < 1024 {
        list[k] = words.get(k);
        k += 1;
    }
    system.set_arguments(&list[..k]);
    true
}

pub fn table(command: DriverCommand) -> (&'static [Flag], &'static [u8], &'static [u8]) {
    match command {
        DriverCommand::Build => (
            &BUILD_FLAGS,
            b"cap build",
            b"Convert, check, assemble and link a program (specification section 13.1).",
        ),
        DriverCommand::Check => (
            &CHECK_FLAGS,
            b"cap check",
            b"Convert and check; nothing is assembled or linked.",
        ),
        DriverCommand::Convert => (
            &CONVERT_FLAGS,
            b"cap convert",
            b"Convert between C, C++, Rust and Cap LISP.",
        ),
        DriverCommand::Watch => (
            &CHECK_FLAGS,
            b"cap watch",
            b"Watch source files and re-run check or build on change.",
        ),
        DriverCommand::Cache => (
            &CACHE_FLAGS,
            b"cap cache",
            b"Inspect or prune a disposable --cache-dir directory.",
        ),
        DriverCommand::Install => (
            &INSTALL_FLAGS,
            b"cap install",
            b"Install every Cap program into DIR under each of its installed names.",
        ),
    }
}

pub fn try_run(system: &mut System) -> Option<i32> {
    let mut a1 = [0u8; PATH];
    let n1 = system.arguments(1, &mut a1)?;
    let w1 = &a1[..n1.min(PATH)];
    let explicit = w1 == b"--driver";
    let command = if explicit {
        let mut a2 = [0u8; PATH];
        let n2 = match system.arguments(2, &mut a2) {
            Some(n) => n,
            None => {
                let common = Common::new();
                report(system, &common, b"C002", b"--driver requires a command");
                return Some(2);
            }
        };
        let w2 = &a2[..n2.min(PATH)];
        match DriverCommand::parse(w2) {
            Some(c) => {
                if !strip_driver_prefix(system) {
                    let common = Common::new();
                    report(system, &common, b"C002", b"the command line is too long");
                    return Some(2);
                }
                c
            }
            None => {
                let common = Common::new();
                problem(system, &common, b"C002", &[b"unknown command `", w2, b"`"]);
                return Some(2);
            }
        }
    } else if w1 == b"convert" {
        DriverCommand::Convert
    } else if w1 == b"watch" {
        DriverCommand::Watch
    } else if w1 == b"cache" {
        DriverCommand::Cache
    } else if w1 == b"install" {
        DriverCommand::Install
    } else if (w1 == b"build" || w1 == b"check") && looks_like_driver_build_or_check(system) {
        if w1 == b"build" {
            DriverCommand::Build
        } else {
            DriverCommand::Check
        }
    } else {
        return None;
    };
    Some(run_command(system, command))
}
