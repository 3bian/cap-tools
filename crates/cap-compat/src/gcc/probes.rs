// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::color::{CYAN, Color, GREEN, RESET};
use cap_common::system::file::File;
use cap_common::system::system::System;

use crate::tool::Tool;

pub struct Probes {
    version: [u8; 64],
    length: usize,
}

pub const BINUTILS: &[u8] = b"2.42";

impl Probes {
    pub const DEFAULT: &'static [u8] = b"13.2.0";
    pub const CLANG: &'static [u8] = b"18.1.8";

    pub fn new(version: &[u8]) -> Probes {
        let mut p = Probes {
            version: [0; 64],
            length: 0,
        };
        let n = if version.len() > 64 {
            64
        } else {
            version.len()
        };
        p.version[..n].copy_from_slice(&version[..n]);
        p.length = n;
        p
    }

    pub fn version(&self, system: &mut System, tool: Tool, name: &[u8]) {
        if tool.is_clang() {
            let _ = system.write(File::OUTPUT, b"clang version ");
            let _ = system.write(File::OUTPUT, &self.version[..self.length]);
            let _ = system.write(File::OUTPUT, b" (Cap ");
            let _ = system.write(File::OUTPUT, name);
            let _ = system.write(File::OUTPUT, b")\n");
        } else {
            let _ = system.write(File::OUTPUT, if tool.is_cxx() { b"g++" } else { b"gcc" });
            let _ = system.write(File::OUTPUT, b" (Cap ");
            let _ = system.write(File::OUTPUT, name);
            let _ = system.write(File::OUTPUT, b") ");
            let _ = system.write(File::OUTPUT, &self.version[..self.length]);
            let _ = system.write(File::OUTPUT, b"\n");
        }
        let _ = system.write(File::OUTPUT, name);
        let _ = system.write(
            File::OUTPUT,
            if tool.is_clang() {
                b": Cap's Clang-compatible driver; runs cap-lang-cc, cap-lisp, cap-as, and cap-ld.\n"
            } else {
                b": Cap's GCC-compatible driver; runs cap-lang-cc, cap-lisp, cap-as, and cap-ld.\n"
            },
        );
    }

    pub fn assembler_version(system: &mut System) {
        let _ = system.write(File::OUTPUT, b"GNU assembler (Cap cap-compat-as) ");
        let _ = system.write(File::OUTPUT, BINUTILS);
        let _ = system.write(File::OUTPUT, b"\n");
    }

    pub fn verbose_version(&self, system: &mut System, tool: Tool, name: &[u8], machine: &[u8]) {
        if tool.is_clang() {
            let _ = system.write(File::ERROR, b"clang version ");
            let _ = system.write(File::ERROR, &self.version[..self.length]);
            let _ = system.write(File::ERROR, b" (");
            let _ = system.write(File::ERROR, name);
            let _ = system.write(File::ERROR, b")\nTarget: ");
            let _ = system.write(File::ERROR, machine);
            let _ = system.write(File::ERROR, b"\nThread model: posix\n");
        } else {
            let _ = system.write(File::ERROR, b"Target: ");
            let _ = system.write(File::ERROR, machine);
            let _ = system.write(File::ERROR, b"\nThread model: posix\ngcc version ");
            let _ = system.write(File::ERROR, &self.version[..self.length]);
            let _ = system.write(File::ERROR, b" (");
            let _ = system.write(File::ERROR, name);
            let _ = system.write(File::ERROR, b")\n");
        }
    }

    pub fn help(system: &mut System, tool: Tool) {
        Self::help_colored(system, tool.name(), Color::Automatic);
    }

    pub fn help_colored(system: &mut System, name: &[u8], color: Color) {
        let ansi = color.enabled(system, File::OUTPUT);
        if ansi {
            let _ = system.write(File::OUTPUT, GREEN);
            let _ = system.write(File::OUTPUT, b"Usage:");
            let _ = system.write(File::OUTPUT, RESET);
            let _ = system.write(File::OUTPUT, b" ");
            let _ = system.write(File::OUTPUT, CYAN);
            let _ = system.write(File::OUTPUT, name);
            let _ = system.write(File::OUTPUT, RESET);
            let _ = system.write(File::OUTPUT, b" [options] file...\n");
        } else {
            let _ = system.write(File::OUTPUT, b"Usage: ");
            let _ = system.write(File::OUTPUT, name);
            let _ = system.write(File::OUTPUT, b" [options] file...\n");
        }
        let _ = system.write(
            File::OUTPUT,
            b"Cap compatibility driver for C/C++ compilation, assembly, and linking.\n",
        );
        if ansi {
            let _ = system.write(File::OUTPUT, GREEN);
            let _ = system.write(File::OUTPUT, b"Options:");
            let _ = system.write(File::OUTPUT, RESET);
            let _ = system.write(File::OUTPUT, b"\n");
        } else {
            let _ = system.write(File::OUTPUT, b"Options:\n");
        }
        let _ = system.write(
            File::OUTPUT,
            b"\
  --help                   Show this usage summary.\n\
  --version                Print compatibility version banner.\n\
  -v                       Print version and target details to stderr.\n\
  -dumpversion             Print short compatibility version.\n\
  -dumpfullversion         Print full compatibility version.\n\
  -dumpmachine             Print target triple.\n\
  -E                       Run the preprocessor only.\n\
  --emit-lisp[=STAGE]      Emit canonical CAP LISP (source, opt, lowered, asm-opt, all).\n\
  --emit-lisp-dir <dir>    Mirror emitted .lisp/.s.lisp files under <dir>.\n\
  --emit-build-manifest <file> Write entry-point LISP build manifest on link.\n\
  --no-lisp                Disable build-folder LISP/manifest emission (OS-pipe only).\n\
  -S                       Stop after emitting assembly.\n\
  -c                       Compile and assemble into an object file without linking.\n\
  -o <file>                Write output to <file>.\n\
  -x <language>            Override input source language.\n\
  -I <dir>                 Append <dir> to header search directories.\n\
  -isystem <dir>           Append <dir> to system header directories.\n\
  -iquote <dir>            Append <dir> to quoted header directories.\n\
  -idirafter <dir>         Append <dir> after standard header directories.\n\
  -D <macro>[=<val>]       Define a preprocessor macro.\n\
  -U <macro>               Undefine a preprocessor macro.\n\
  -include <file>          Process <file> before the main input.\n",
        );
        let _ = system.write(
            File::OUTPUT,
            b"  -imacros <file>          Import macro definitions from <file> before input.\n\
  -O<level>                Choose optimisation level (0, 1, 2, 3, s, z, g).\n\
  -g[level]                Emit debug metadata.\n\
  -std=<standard>          Select C or C++ language standard.\n\
  -march=<isa>             Select RISC-V ISA string.\n\
  -mabi=<abi>              Select RISC-V or CHERI ABI.\n\
  -mcpu=<cpu>              Select target RISC-V CPU profile.\n\
  -mcmodel=<model>         Select RISC-V code model (medlow, medany).\n\
  -M, -MM, -MD, -MMD       Emit Make dependency rules (-MF, -MT, -MQ, -MP).\n\
  -W<warning>, -w          Adjust warning flags.\n\
  -L <dir>, -l <lib>       Add linker search directory or static library.\n\
  -Wl,<options>            Forward comma-separated flags to cap-ld.\n\
  -Xlinker <arg>           Forward a single flag to cap-ld.\n\
  -T <script>, -e <sym>    Pass linker script or entry point symbol.\n\
  -shared, -pie, -no-pie   Select shared or position-independent link mode.\n\
  -static, -r, -s          Link statically, relocatably, or strip symbol tables.\n\
  -nostdlib, -nostartfiles Omit Cap default runtime libraries or startup code.\n\
  --color <when>           Colouring: auto, always, never.\n\
  --print                  Show translated Cap commands without executing.\n",
        );
    }
}
