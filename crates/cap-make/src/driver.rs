// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::commands::Commands;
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
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::target::target::{TARGET_FLAGS, Target};
use cap_common::text::path::dirname;

pub const PATH: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DriverCommand {
    Build,
    Check,
    Convert,
    Watch,
    Cache,
    Install,
}

impl DriverCommand {
    pub fn parse(name: &[u8]) -> Option<DriverCommand> {
        if name == b"build" {
            Some(DriverCommand::Build)
        } else if name == b"check" {
            Some(DriverCommand::Check)
        } else if name == b"convert" {
            Some(DriverCommand::Convert)
        } else if name == b"watch" {
            Some(DriverCommand::Watch)
        } else if name == b"cache" {
            Some(DriverCommand::Cache)
        } else if name == b"install" {
            Some(DriverCommand::Install)
        } else {
            None
        }
    }
}

pub static BUILD_FLAGS: [Flag; 27] = [
    Flag::new(
        b"FILES",
        Takes::Position,
        b"",
        b"sources, assembly and objects, by extension (cap help)",
    ),
    Flag::new(
        b"-o",
        Takes::Value,
        b"FILE",
        b"the program to write (default a.out)",
    ),
    Flag::new(
        b"--release",
        Takes::Nothing,
        b"",
        b"run cap-opt on each unit's LISP and assembly",
    ),
    Flag::new(
        b"--facts",
        Takes::Value,
        b"FILE",
        b"write the compilation and every unit's facts to FILE",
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
        b"--ignore-raii",
        Takes::Nothing,
        b"",
        b"allow unproven RAII ownership even under --strict",
    ),
    Flag::new(
        b"--strict-safety",
        Takes::Nothing,
        b"",
        b"treat unproven RAII, temporal and spatial as errors",
    ),
    Flag::new(
        b"--defer-cross-tu-warnings",
        Takes::Nothing,
        b"",
        b"defer unproven external-callee warnings to Stage 5",
    ),
    Flag::new(
        b"--contracts",
        Takes::Value,
        b"FILE",
        b"contracts for the converters; repeatable",
    ),
    Flag::new(
        b"--emit-signatures",
        Takes::Value,
        b"FILE",
        b"write the one C or C++ file's signatures to FILE",
    ),
    Flag::new(
        b"--crate-type",
        Takes::Value,
        b"bin|lib",
        b"build one Rust file as a crate root with its `mod` files",
    ),
    Flag::new(
        b"--crate-name",
        Takes::Value,
        b"NAME",
        b"the crate's name (default the root file's stem)",
    ),
    Flag::new(
        b"--edition",
        Takes::Value,
        b"2021|2024",
        b"the crate's Rust edition (default 2024)",
    ),
    Flag::new(
        b"--cfg",
        Takes::Value,
        b"NAME[=\"VALUE\"]",
        b"set a #[cfg] name for the crate; repeatable",
    ),
    Flag::new(
        b"--extern",
        Takes::Value,
        b"NAME=PATH",
        b"a library crate built by cap (PATH.rlib); repeatable",
    ),
    Flag::new(
        b"--test",
        Takes::Nothing,
        b"",
        b"build one test program per #[test] function",
    ),
    Flag::new(
        b"--dep-info",
        Takes::Value,
        b"FILE",
        b"write the crate's files as a Makefile rule, OUT: FILES",
    ),
    Flag::new(
        b"--cache-dir",
        Takes::Value,
        b"DIR",
        b"cache interfaces, checks and objects in DIR",
    ),
    Flag::new(
        b"--no-cache",
        Takes::Nothing,
        b"",
        b"ignore --cache-dir and force a full rebuild",
    ),
    Flag::new(
        b"--watch",
        Takes::Nothing,
        b"",
        b"re-run on input file changes",
    ),
    Flag::new(
        b"--build-dir",
        Takes::Value,
        b"DIR",
        b"keep intermediate LISP in DIR (default .cap-build)",
    ),
    TARGET_FLAGS[0],
    TARGET_FLAGS[1],
    TARGET_FLAGS[2],
    TARGET_FLAGS[3],
    TARGET_FLAGS[4],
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

pub struct Usage {
    pub code: &'static [u8],
    pub detail: [u8; 256],
    pub length: usize,
}

impl Usage {
    pub fn new(code: &'static [u8], parts: &[&[u8]]) -> Usage {
        let mut u = Usage {
            code,
            detail: [0; 256],
            length: 0,
        };
        let mut k = 0;
        while k < parts.len() {
            let p = parts[k];
            let mut i = 0;
            while i < p.len() && u.length < 256 {
                u.detail[u.length] = p[i];
                u.length += 1;
                i += 1;
            }
            k += 1;
        }
        u
    }

    pub fn text(&self) -> &[u8] {
        &self.detail[..self.length]
    }
}

pub struct Options {
    pub command: DriverCommand,
    pub common: Common,
    pub target: Target,
    pub inputs: Words,
    pub target_flags: Words,
    pub common_flags: Words,
    pub contracts: Words,
    pub ignore_spatial: bool,
    pub ignore_temporal: bool,
    pub ignore_raii: bool,
    pub strict_safety: bool,
    pub defer_cross_tu_warnings: bool,
    pub release: bool,
    pub output: [u8; PATH],
    pub output_length: usize,
    pub facts: [u8; PATH],
    pub facts_length: usize,
    pub signatures: [u8; PATH],
    pub signatures_length: usize,
    pub to: Option<Language>,
    pub crate_type: [u8; 16],
    pub crate_type_length: usize,
    pub crate_name: [u8; 256],
    pub crate_name_length: usize,
    pub edition: [u8; 8],
    pub edition_length: usize,
    pub cfg: Words,
    pub externs: Words,
    pub test: bool,
    pub dep_info: [u8; PATH],
    pub dep_info_length: usize,
    pub only: [u8; 256],
    pub only_length: usize,
    pub build_dir: [u8; PATH],
    pub build_dir_length: usize,
    pub cache_dir: [u8; PATH],
    pub cache_dir_length: usize,
    pub no_cache: bool,
    pub watch: bool,
}

fn keep_path(to: &mut [u8; PATH], from: &[u8]) -> Option<usize> {
    if from.is_empty() || from.len() > PATH {
        return None;
    }
    to[..from.len()].copy_from_slice(from);
    Some(from.len())
}

impl Options {
    pub fn new(command: DriverCommand) -> Options {
        Options {
            command,
            common: Common::new(),
            target: Target::new(),
            inputs: Words::new(),
            target_flags: Words::new(),
            common_flags: Words::new(),
            contracts: Words::new(),
            ignore_spatial: false,
            ignore_temporal: false,
            ignore_raii: false,
            strict_safety: false,
            defer_cross_tu_warnings: false,
            release: false,
            output: [0; PATH],
            output_length: 0,
            facts: [0; PATH],
            facts_length: 0,
            signatures: [0; PATH],
            signatures_length: 0,
            to: None,
            crate_type: [0; 16],
            crate_type_length: 0,
            crate_name: [0; 256],
            crate_name_length: 0,
            edition: [0; 8],
            edition_length: 0,
            cfg: Words::new(),
            externs: Words::new(),
            test: false,
            dep_info: [0; PATH],
            dep_info_length: 0,
            only: [0; 256],
            only_length: 0,
            build_dir: [0; PATH],
            build_dir_length: 0,
            cache_dir: [0; PATH],
            cache_dir_length: 0,
            no_cache: false,
            watch: false,
        }
    }

    pub fn only(&self) -> &[u8] {
        &self.only[..self.only_length]
    }

    pub fn build_dir(&self) -> &[u8] {
        if self.build_dir_length > 0 {
            &self.build_dir[..self.build_dir_length]
        } else {
            b".cap-build"
        }
    }

    pub fn cache_dir(&self) -> &[u8] {
        &self.cache_dir[..self.cache_dir_length]
    }

    pub fn output(&self) -> &[u8] {
        &self.output[..self.output_length]
    }

    pub fn facts(&self) -> &[u8] {
        &self.facts[..self.facts_length]
    }

    pub fn signatures(&self) -> &[u8] {
        &self.signatures[..self.signatures_length]
    }

    pub fn parse(&mut self, system: &mut System, arguments: &mut Arguments) -> Result<(), Usage> {
        let mut named = false;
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
            match self.target.parse(flag, v) {
                Ok(true) => {
                    if !self.target_flags.add(flag) || !self.target_flags.add(v) {
                        return Err(Usage::new(b"C002", &[b"the command line is too long"]));
                    }
                    continue;
                }
                Ok(false) => {}
                Err(p) => return Err(Usage::new(p.code, &[p.text()])),
            }
            let ok = if flag.is_empty() {
                if !named {
                    named = true;
                    true
                } else {
                    self.inputs.add(v)
                }
            } else if flag == b"-o" {
                match keep_path(&mut self.output, v) {
                    Some(n) => {
                        self.output_length = n;
                        true
                    }
                    None => false,
                }
            } else if flag == b"--facts" {
                match keep_path(&mut self.facts, v) {
                    Some(n) => {
                        self.facts_length = n;
                        true
                    }
                    None => false,
                }
            } else if flag == b"--emit-signatures" {
                match keep_path(&mut self.signatures, v) {
                    Some(n) => {
                        self.signatures_length = n;
                        true
                    }
                    None => false,
                }
            } else if flag == b"--contracts" {
                self.contracts.add(flag) && self.contracts.add(v)
            } else if flag == b"--release" {
                self.release = true;
                true
            } else if flag == b"--ignore-spatial" {
                self.ignore_spatial = true;
                true
            } else if flag == b"--ignore-temporal" {
                self.ignore_temporal = true;
                true
            } else if flag == b"--ignore-raii" {
                self.ignore_raii = true;
                true
            } else if flag == b"--strict-safety" {
                self.strict_safety = true;
                true
            } else if flag == b"--defer-cross-tu-warnings" {
                self.defer_cross_tu_warnings = true;
                true
            } else if flag == b"--crate-type" {
                if v == b"bin" || v == b"lib" || v == b"rlib" {
                    self.crate_type[..v.len()].copy_from_slice(v);
                    self.crate_type_length = v.len();
                    true
                } else {
                    false
                }
            } else if flag == b"--crate-name" {
                if v.is_empty() || v.len() > self.crate_name.len() {
                    false
                } else {
                    self.crate_name[..v.len()].copy_from_slice(v);
                    self.crate_name_length = v.len();
                    true
                }
            } else if flag == b"--edition" {
                if v == b"2021" || v == b"2024" {
                    self.edition[..4].copy_from_slice(v);
                    self.edition_length = 4;
                    true
                } else {
                    false
                }
            } else if flag == b"--cfg" {
                !v.is_empty() && self.cfg.add(v)
            } else if flag == b"--extern" {
                !v.is_empty() && self.externs.add(v)
            } else if flag == b"--dep-info" {
                match keep_path(&mut self.dep_info, v) {
                    Some(n) => {
                        self.dep_info_length = n;
                        true
                    }
                    None => false,
                }
            } else if flag == b"--only" {
                if v.is_empty() || v.len() > self.only.len() {
                    false
                } else {
                    self.only[..v.len()].copy_from_slice(v);
                    self.only_length = v.len();
                    true
                }
            } else if flag == b"--build-dir" {
                match keep_path(&mut self.build_dir, v) {
                    Some(n) => {
                        self.build_dir_length = n;
                        true
                    }
                    None => false,
                }
            } else if flag == b"--cache-dir" {
                match keep_path(&mut self.cache_dir, v) {
                    Some(n) => {
                        self.cache_dir_length = n;
                        true
                    }
                    None => false,
                }
            } else if flag == b"--no-cache" {
                self.no_cache = true;
                true
            } else if flag == b"--watch" {
                self.watch = true;
                true
            } else if flag == b"--test" {
                self.test = true;
                true
            } else if flag == b"--to" {
                self.to = Language::from_name(v);
                self.to.is_some()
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

pub struct Tool {
    directory: [u8; PATH],
    length: usize,
}

impl Tool {
    pub fn find(system: &System) -> Option<Tool> {
        let mut program = [0u8; PATH];
        let n = match system.program(&mut program) {
            Some(n) if n <= PATH => n,
            _ => return None,
        };
        let d = dirname(&program[..n]);
        let mut t = Tool {
            directory: [0; PATH],
            length: d.len(),
        };
        t.directory[..d.len()].copy_from_slice(d);
        Some(t)
    }

    pub fn directory(&self) -> &[u8] {
        &self.directory[..self.length]
    }

    pub fn path(&self, name: &[u8], out: &mut [u8; PATH]) -> Option<usize> {
        let n = self.length + 1 + name.len();
        if n > PATH {
            return None;
        }
        out[..self.length].copy_from_slice(self.directory());
        out[self.length] = b'/';
        out[self.length + 1..n].copy_from_slice(name);
        Some(n)
    }

    pub fn exists(&self, system: &mut System, name: &[u8]) -> bool {
        let mut p = [0u8; PATH];
        let n = match self.path(name, &mut p) {
            Some(n) => n,
            None => return false,
        };
        match system.open(&p[..n], Access::Read) {
            Ok(f) => {
                system.close(f);
                true
            }
            Err(_) => false,
        }
    }
}

pub fn run_all(system: &mut System, tool: &Tool, c: &Commands) -> i32 {
    c.run(system, tool.directory())
}

pub fn format_clojure_in_place(system: &mut System, tool: &Tool, path: &[u8]) -> bool {
    let mut c = Commands::new();
    c.runner = b"cap";
    c.add(b"cap-fmt");
    c.arg(b"--clojure");
    c.arg(b"--in-place");
    c.arg(path);
    c.run(system, tool.directory()) == 0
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

fn flag_name(arg: &[u8]) -> &[u8] {
    let mut i = 0;
    while i < arg.len() && arg[i] != b'=' {
        i += 1;
    }
    &arg[..i]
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
    let tool = match Tool::find(system) {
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
