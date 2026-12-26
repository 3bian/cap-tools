// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::file::File;
use cap_common::system::system::System;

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

fn usage(system: &mut System, given: &[u8]) -> i32 {
    let _ = system.write(File::ERROR, b"cap-compat: unknown tool '");
    let _ = system.write(File::ERROR, given);
    let _ = system.write(
        File::ERROR,
        b"'; run as cap-compat-NAME or cap-compat NAME, NAME one of: ar as cargo cc c++ clang clang++ gcc g++ ld ld.bfd ld.lld llvm-ar llvm-nm llvm-objcopy llvm-ranlib nm objcopy ranlib rustc\n",
    );
    2
}

pub fn run_tool(system: &mut System, tool: Tool) -> i32 {
    run_with(system, tool, 1)
}

pub fn run(system: &mut System) -> i32 {
    let mut name = [0u8; PATH];
    let n = match system.arguments(0, &mut name) {
        Some(n) if n <= PATH => n,
        _ => 0,
    };
    let mut first = 1;
    let tool = if basename(&name[..n]) == b"cap-compat" {
        let mut given = [0u8; PATH];
        let g = match system.arguments(1, &mut given) {
            Some(g) if g <= PATH => g,
            _ => return usage(system, b""),
        };
        let arg1 = &given[..g];
        if arg1 == b"--help" || arg1 == b"-h" {
            let _ = system.write(File::OUTPUT, HELP);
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
        first = 2;
        match Tool::from_name(arg1) {
            Some(t) if basename(arg1) == arg1 => t,
            _ => return usage(system, arg1),
        }
    } else {
        match Tool::from_name(&name[..n]) {
            Some(t) => t,
            None => return usage(system, basename(&name[..n])),
        }
    };
    run_with(system, tool, first)
}

fn run_with(system: &mut System, tool: Tool, first: usize) -> i32 {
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
            let _ = system.write(File::ERROR, tool.name());
            let _ = system.write(
                File::ERROR,
                if p == Problem::Deep {
                    b": error: @file nested too deeply\n"
                } else {
                    b": error: the command line is too long\n"
                },
            );
            return 1;
        }
    }
    let mut program = [0u8; PATH];
    let pn = match system.program(&mut program) {
        Some(p) if p <= PATH => p,
        _ => {
            let _ = system.write(
                File::ERROR,
                b"cap-compat: cannot tell where it was run from\n",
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
            crate::gcc::options::run(system, tool, &line, &directory[..dn])
        }
        Tool::As => crate::assembler::options::run(system, &line, &directory[..dn]),
        Tool::Ld => crate::ld::options::run(system, &line, &directory[..dn]),
        Tool::Nm => crate::nm::options::run(system, &line),
        Tool::Ar => crate::ar::options::run(system, &line),
        Tool::Objcopy => crate::objcopy::options::run(system, &line),
        Tool::Objdump => crate::readelf::run_objdump(system, &line),
        Tool::Ranlib => crate::ar::options::run_ranlib(system, &line),
        Tool::Readelf => crate::readelf::run(system, &line),
        Tool::Rustc => crate::rustc::options::run(system, &line, &directory[..dn]),
        Tool::Strip => crate::objcopy::options::run_strip(system, &line),
        Tool::Cargo => crate::cargo::options::run(system, &line, &directory[..dn]),
    }
}
