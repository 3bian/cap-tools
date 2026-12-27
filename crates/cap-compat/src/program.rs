// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::color::Color;
use cap_common::system::file::File;
use cap_common::system::system::System;

use crate::flags::{write_error_parts, write_help_colored};
use crate::response::{Problem, Response};
use crate::tool::Tool;
use crate::words::Words;
use cap_common::text::path::{basename, dirname};

const PATH: usize = 4096;

const HELP: &[u8] = b"\
GNU, LLVM, and Rust-compatible toolchain driver for Cap.

Usage: cap-compat [OPTIONS] <TOOL> [ARGS...]

Tools:
  gcc, cc, g++, c++        GCC-compatible C/C++ drivers for Cap
  clang, clang++           Clang-compatible C/C++ drivers for Cap
  as                       GNU as-compatible RISC-V assembler for Cap
  ld, ld.bfd, ld.lld       GNU ld / lld-compatible RISC-V linker for Cap
  ar, llvm-ar              ar-compatible archive tool for Cap
  ranlib, llvm-ranlib      ranlib-compatible archive index tool for Cap
  nm, llvm-nm              nm-compatible symbol lister for Cap
  objcopy, llvm-objcopy    objcopy-compatible binary extractor for Cap
  rustc                    rustc-compatible driver for Cap (base Rust)
  cargo                    Cargo-compatible driver for Cap (path deps)

Cross-triple prefixes (riscv64-*, riscv32-*, cheriot-*) are also accepted.

Options:
  -h, --help               Print help
  -V, --version            Print version
  --help-lisp              Print help as LISP

Run 'cap-compat <TOOL> --help' for tool-specific options.
";

const HELP_LISP: &[u8] = b"\
(program cap-compat \"GNU, LLVM, and Rust-compatible toolchain driver for Cap.\")
(flag \"-h\" nothing \"Print help\")
(flag \"--help\" nothing \"Print help\")
(flag \"-V\" nothing \"Print version\")
(flag \"--version\" nothing \"Print version\")
(flag \"--help-lisp\" nothing \"Print help as LISP\")
(command ar \"ar-compatible archive driver for Cap\")
(command as \"GNU as-compatible RISC-V assembler driver for Cap\")
(command c++ \"GCC-compatible C++ compiler driver for Cap\")
(command cargo \"Cargo-compatible build driver for Cap (path dependencies only)\")
(command cc \"GCC-compatible C compiler driver for Cap\")
(command clang \"Clang-compatible C compiler driver for Cap\")
(command clang++ \"Clang-compatible C++ compiler driver for Cap\")
(command g++ \"GCC-compatible C++ compiler driver for Cap\")
(command gcc \"GCC-compatible C compiler driver for Cap\")
(command ld \"GNU ld-compatible RISC-V linker driver for Cap\")
(command ld.bfd \"GNU ld-compatible RISC-V linker driver for Cap\")
(command ld.lld \"lld-compatible RISC-V linker driver for Cap\")
(command llvm-ar \"llvm-ar-compatible archive driver for Cap\")
(command llvm-nm \"llvm-nm-compatible symbol lister for Cap\")
(command llvm-objcopy \"llvm-objcopy-compatible raw binary extractor for Cap\")
(command llvm-ranlib \"llvm-ranlib-compatible archive index driver for Cap\")
(command nm \"nm-compatible symbol lister for Cap\")
(command objcopy \"objcopy-compatible raw binary extractor for Cap\")
(command ranlib \"ranlib-compatible archive index driver for Cap\")
(command rustc \"rustc-compatible compiler driver for Cap (base Rust)\")
";

fn usage(system: &mut System, color: Color, given: &[u8]) -> i32 {
    write_error_parts(
        system,
        b"cap-compat",
        color,
        b"C001",
        &[
            b"unknown tool '",
            given,
            b"'; run as cap-compat-NAME or cap-compat NAME, NAME one of: ar as cargo cc c++ clang clang++ gcc g++ ld ld.bfd ld.lld llvm-ar llvm-nm llvm-objcopy llvm-ranlib nm objcopy ranlib rustc",
        ],
    );
    2
}

pub fn run_tool(system: &mut System, tool: Tool) -> i32 {
    run_with(system, tool, tool.name(), 1)
}

fn top_color(system: &mut System) -> Color {
    let mut color = Color::Automatic;
    let mut i = 1usize;
    let mut arg = [0u8; PATH];
    while let Some(n) = system.arguments(i, &mut arg) {
        let a = &arg[..n.min(PATH)];
        if a == b"--color" {
            i += 1;
            if let Some(vn) = system.arguments(i, &mut arg)
                && let Some(c) = Color::parse(&arg[..vn.min(PATH)])
            {
                color = c;
            }
        } else if a.starts_with(b"--color=")
            && let Some(c) = Color::parse(&a[8..])
        {
            color = c;
        }
        i += 1;
    }
    color
}

pub fn run(system: &mut System) -> i32 {
    let mut name = [0u8; PATH];
    let n = match system.arguments(0, &mut name) {
        Some(n) if n <= PATH => n,
        _ => 0,
    };
    let mut first = 1;
    let (tool, display_name) = if basename(&name[..n]) == b"cap-compat" {
        let mut given = [0u8; PATH];
        let mut arg_idx = 1usize;
        let mut g = 0usize;
        let mut top_col = Color::Automatic;
        while let Some(len) = system.arguments(arg_idx, &mut given) {
            if len > PATH {
                return usage(system, top_col, b"");
            }
            let a = &given[..len];
            if a == b"--color" {
                arg_idx += 1;
                if let Some(vn) = system.arguments(arg_idx, &mut given)
                    && vn <= PATH
                    && let Some(c) = Color::parse(&given[..vn])
                {
                    top_col = c;
                    arg_idx += 1;
                    continue;
                }
                return usage(system, top_col, b"--color");
            }
            if a.starts_with(b"--color=") {
                if let Some(c) = Color::parse(&a[8..]) {
                    top_col = c;
                    arg_idx += 1;
                    continue;
                }
                return usage(system, top_col, a);
            }
            g = len;
            break;
        }
        if g == 0 {
            return usage(system, top_col, b"");
        }
        let arg1 = &given[..g];
        if arg1 == b"--help" || arg1 == b"-h" {
            let color = if top_col != Color::Automatic {
                top_col
            } else {
                top_color(system)
            };
            write_help_colored(system, color, HELP);
            return 0;
        }
        if arg1 == b"-V" || arg1 == b"--version" {
            let _ = system.write(File::OUTPUT, b"cap-compat 0.1.0\n");
            return 0;
        }
        if arg1 == b"--help-lisp" {
            let _ = system.write(File::OUTPUT, HELP_LISP);
            return 0;
        }
        first = arg_idx + 1;
        match Tool::from_name(arg1) {
            Some(t) if basename(arg1) == arg1 => (t, t.display_name(arg1)),
            _ => return usage(system, top_col, arg1),
        }
    } else {
        let invoked = &name[..n];
        match Tool::from_name(invoked) {
            Some(t) => (t, t.display_name(invoked)),
            None => {
                let c = top_color(system);
                return usage(system, c, basename(invoked));
            }
        }
    };
    run_with(system, tool, display_name, first)
}

fn run_with(system: &mut System, tool: Tool, display_name: &[u8], first: usize) -> i32 {
    let mut line = Words::new();
    let mut response = Response::new();
    let mut argument = [0u8; 65536];
    let mut i = first;
    while let Some(a) = system.arguments(i, &mut argument) {
        i += 1;
        let problem = if a > argument.len() {
            Some(Problem::Full)
        } else {
            response.add(system, &argument[..a], &mut line).err()
        };
        if let Some(p) = problem {
            write_error_parts(
                system,
                display_name,
                Color::Automatic,
                b"",
                &[if p == Problem::Deep {
                    b"@file nested too deeply" as &[u8]
                } else {
                    b"the command line is too long"
                }],
            );
            return 1;
        }
    }
    let mut program = [0u8; PATH];
    let pn = match system.program(&mut program) {
        Some(p) if p <= PATH => p,
        _ => {
            write_error_parts(
                system,
                b"cap-compat",
                Color::Automatic,
                b"",
                &[b"cannot tell where it was run from"],
            );
            return 1;
        }
    };
    let mut directory = [0u8; PATH];
    let d = dirname(&program[..pn]);
    let dn = d.len();
    directory[..dn].copy_from_slice(d);
    match tool {
        Tool::Gcc | Tool::Gxx | Tool::Clang | Tool::Clangxx => {
            crate::gcc::options::run(system, tool, display_name, &line, &directory[..dn])
        }
        Tool::As => crate::assembler::options::run(system, &line, &directory[..dn]),
        Tool::Ld => crate::ld::options::run(system, &line, &directory[..dn]),
        Tool::Nm => crate::nm::options::run(system, &line),
        Tool::Ar => crate::ar::options::run(system, &line),
        Tool::Objcopy => crate::objcopy::options::run(system, &line),
        Tool::Objdump => crate::readelf::run_objdump(system, &line),
        Tool::Ranlib => crate::ar::options::run_ranlib(system, &line),
        Tool::Readelf => crate::readelf::run(system, &line),
        Tool::Rustc => crate::rustc::options::run(system, display_name, &line, &directory[..dn]),
        Tool::Strip => crate::objcopy::options::run_strip(system, &line),
        Tool::Cargo => crate::cargo::options::run(system, &line, &directory[..dn]),
    }
}
