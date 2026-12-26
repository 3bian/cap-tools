// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::file::File;
use cap_common::system::system::System;

use crate::commands::Commands;
use crate::flags::{Flag, Flags, Refusal, refuse};
use crate::gcc::options::{Value, value};
use crate::style::Style;
use crate::target::{rust_triple, write_rust_triples};
use crate::tool::Tool;
use crate::words::Words;

const CRATE_TYPE: u8 = 1;
const CRATE_NAME: u8 = 2;
const EDITION: u8 = 3;
const EMIT: u8 = 4;
const CODEGEN: u8 = 5;
const SEARCH: u8 = 6;
const EXTERN: u8 = 7;
const CFG: u8 = 8;
const TARGET: u8 = 9;
const OUTPUT: u8 = 10;
const OUT_DIR: u8 = 11;
const TEST: u8 = 12;
const DEBUG: u8 = 13;
const OPTIMISE: u8 = 14;
const VERSION: u8 = 15;
const PRINT: u8 = 16;
const TEMP_DIR: u8 = 17;
const NOTHING: u8 = 18;
const HELP: u8 = 19;
const VERSION_VERBOSE: u8 = 20;
const VERBOSE: u8 = 21;
const PRINT_KIND: u8 = 22;
const EXPLAIN: u8 = 23;
const EMIT_LISP: u8 = 24;
const COLOR: u8 = 25;

pub static FLAGS: [Flag; 64] = [
    Flag::new(b"--crate-type=", Style::Joined, CRATE_TYPE),
    Flag::new(b"--crate-type", Style::Separate, CRATE_TYPE),
    Flag::new(b"--crate-name=", Style::Joined, CRATE_NAME),
    Flag::new(b"--crate-name", Style::Separate, CRATE_NAME),
    Flag::new(b"--edition=", Style::Joined, EDITION),
    Flag::new(b"--edition", Style::Separate, EDITION),
    Flag::new(b"--emit=", Style::Joined, EMIT),
    Flag::new(b"--emit", Style::Separate, EMIT),
    Flag::new(b"--emit-lisp", Style::Single, EMIT_LISP),
    Flag::new(b"-C", Style::Separate, CODEGEN),
    Flag::new(b"--codegen=", Style::Joined, CODEGEN),
    Flag::new(b"--codegen", Style::Separate, CODEGEN),
    Flag::new(b"-L", Style::Separate, SEARCH),
    Flag::new(b"--extern=", Style::Joined, EXTERN),
    Flag::new(b"--extern", Style::Separate, EXTERN),
    Flag::new(b"--cfg=", Style::Joined, CFG),
    Flag::new(b"--cfg", Style::Separate, CFG),
    Flag::new(b"--target=", Style::Joined, TARGET),
    Flag::new(b"--target", Style::Separate, TARGET),
    Flag::new(b"-o", Style::Separate, OUTPUT),
    Flag::new(b"--out-dir=", Style::Joined, OUT_DIR),
    Flag::new(b"--out-dir", Style::Separate, OUT_DIR),
    Flag::new(b"--test", Style::Single, TEST),
    Flag::new(b"-g", Style::Single, DEBUG),
    Flag::new(b"-O", Style::Single, OPTIMISE),
    Flag::new(b"-V", Style::Single, VERSION),
    Flag::new(b"--version", Style::Single, VERSION),
    Flag::new(b"-A", Style::Separate, NOTHING),
    Flag::new(b"-W", Style::Separate, NOTHING),
    Flag::new(b"-D", Style::Separate, NOTHING),
    Flag::new(b"--print", Style::Single, PRINT),
    Flag::new(b"--temp-dir", Style::Separate, TEMP_DIR),
    Flag::new(b"-h", Style::Single, HELP),
    Flag::new(b"--help", Style::Single, HELP),
    Flag::new(b"-vV", Style::Single, VERSION_VERBOSE),
    Flag::new(b"-v", Style::Single, VERBOSE),
    Flag::new(b"--verbose", Style::Single, VERBOSE),
    Flag::new(b"--print=", Style::Joined, PRINT_KIND),
    Flag::new(b"-F", Style::Separate, NOTHING),
    Flag::new(b"--allow=", Style::Joined, NOTHING),
    Flag::new(b"--allow", Style::Separate, NOTHING),
    Flag::new(b"--warn=", Style::Joined, NOTHING),
    Flag::new(b"--warn", Style::Separate, NOTHING),
    Flag::new(b"--deny=", Style::Joined, NOTHING),
    Flag::new(b"--deny", Style::Separate, NOTHING),
    Flag::new(b"--forbid=", Style::Joined, NOTHING),
    Flag::new(b"--forbid", Style::Separate, NOTHING),
    Flag::new(b"--cap-lints=", Style::Joined, NOTHING),
    Flag::new(b"--cap-lints", Style::Separate, NOTHING),
    Flag::new(b"--color=", Style::Joined, COLOR),
    Flag::new(b"--color", Style::Separate, COLOR),
    Flag::new(b"--error-format=", Style::Joined, NOTHING),
    Flag::new(b"--error-format", Style::Separate, NOTHING),
    Flag::new(b"--json=", Style::Joined, NOTHING),
    Flag::new(b"--json", Style::Separate, NOTHING),
    Flag::new(b"--check-cfg=", Style::Joined, NOTHING),
    Flag::new(b"--check-cfg", Style::Separate, NOTHING),
    Flag::new(b"--sysroot=", Style::Joined, NOTHING),
    Flag::new(b"--sysroot", Style::Separate, NOTHING),
    Flag::new(b"--remap-path-prefix=", Style::Joined, NOTHING),
    Flag::new(b"--remap-path-prefix", Style::Separate, NOTHING),
    Flag::new(b"-l", Style::Separate, NOTHING),
    Flag::new(b"--explain=", Style::Joined, EXPLAIN),
    Flag::new(b"--explain", Style::Separate, EXPLAIN),
];

fn is_print_kind(s: &[u8]) -> bool {
    s == b"cfg"
        || s == b"target-list"
        || s == b"sysroot"
        || s == b"target-libdir"
        || s == b"file-names"
        || s == b"crate-name"
        || s == b"host-tuple"
        || s == b"native-static-libs"
        || s == b"calling-conventions"
}

const MANY: usize = 64;

pub struct Options {
    pub crate_type: Option<Value>,
    pub crate_name: Option<Value>,
    pub edition: Option<Value>,
    pub emit: Option<Value>,
    pub codegen: [Value; MANY],
    pub codegen_count: usize,
    pub search: [Value; MANY],
    pub search_count: usize,
    pub externs: [Value; MANY],
    pub extern_count: usize,
    pub cfgs: [Value; MANY],
    pub cfg_count: usize,
    pub target: Option<Value>,
    pub output: Option<Value>,
    pub out_dir: Option<Value>,
    pub test: bool,
    pub optimise: bool,
    pub help: bool,
    pub emit_lisp: bool,
    pub color: Option<Value>,
    pub version: bool,
    pub version_verbose: bool,
    pub verbose: bool,
    pub print: bool,
    pub print_kind: Option<Value>,
    pub explain: Option<Value>,
    pub temp_dir: Option<Value>,
    pub input: Option<usize>,
}

impl Options {
    pub fn new() -> Options {
        Options {
            crate_type: None,
            crate_name: None,
            edition: None,
            emit: None,
            codegen: [(0, 0); MANY],
            codegen_count: 0,
            search: [(0, 0); MANY],
            search_count: 0,
            externs: [(0, 0); MANY],
            extern_count: 0,
            cfgs: [(0, 0); MANY],
            cfg_count: 0,
            target: None,
            output: None,
            out_dir: None,
            test: false,
            optimise: false,
            help: false,
            emit_lisp: false,
            color: None,
            version: false,
            version_verbose: false,
            verbose: false,
            print: false,
            print_kind: None,
            explain: None,
            temp_dir: None,
            input: None,
        }
    }

    pub fn parse(&mut self, line: &Words) -> Result<(), Refusal> {
        let flags = Flags::new(&FLAGS);
        let mut i = 0;
        while i < line.count() {
            let a = line.get(i);
            let here = i;
            i += 1;
            if a.is_empty() || a[0] != b'-' {
                if self.input.is_some() {
                    return Err(Refusal {
                        argument: here,
                        reason: b"rustc reads one crate root",
                    });
                }
                self.input = Some(here);
                continue;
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
                CRATE_TYPE => self.crate_type = Some(at),
                CRATE_NAME => self.crate_name = Some(at),
                EDITION => self.edition = Some(at),
                EMIT => self.emit = Some(at),
                CODEGEN => {
                    if self.codegen_count == MANY {
                        return Err(full);
                    }
                    self.codegen[self.codegen_count] = at;
                    self.codegen_count += 1;
                }
                SEARCH => {
                    if self.search_count == MANY {
                        return Err(full);
                    }
                    self.search[self.search_count] = at;
                    self.search_count += 1;
                }
                EXTERN => {
                    if self.extern_count == MANY {
                        return Err(full);
                    }
                    self.externs[self.extern_count] = at;
                    self.extern_count += 1;
                }
                CFG => {
                    if self.cfg_count == MANY {
                        return Err(full);
                    }
                    self.cfgs[self.cfg_count] = at;
                    self.cfg_count += 1;
                }
                TARGET => self.target = Some(at),
                OUTPUT => self.output = Some(at),
                OUT_DIR => self.out_dir = Some(at),
                TEST => self.test = true,
                OPTIMISE => self.optimise = true,
                HELP => self.help = true,
                EMIT_LISP => self.emit_lisp = true,
                COLOR => {
                    let v = value(line, at);
                    if v != b"auto" && v != b"always" && v != b"never" {
                        return Err(Refusal {
                            argument: here,
                            reason: b"--color takes auto, always or never",
                        });
                    }
                    self.color = Some(at);
                }
                VERSION => self.version = true,
                VERSION_VERBOSE => self.version_verbose = true,
                VERBOSE => self.verbose = true,
                PRINT => {
                    if i < line.count() && is_print_kind(line.get(i)) {
                        self.print_kind = Some((i, 0));
                        i += 1;
                    } else {
                        self.print = true;
                    }
                }
                PRINT_KIND => {
                    if !is_print_kind(value(line, at)) {
                        return Err(Refusal {
                            argument: here,
                            reason: b"unknown --print kind",
                        });
                    }
                    self.print_kind = Some(at);
                }
                EXPLAIN => self.explain = Some(at),
                TEMP_DIR => self.temp_dir = Some(at),
                _ => {}
            }
        }
        Ok(())
    }
}

struct Emit {
    link: bool,
    metadata: bool,
    dep_info: bool,
    lisp: bool,
}

fn emit(text: &[u8]) -> Result<Emit, &'static [u8]> {
    let mut e = Emit {
        link: false,
        metadata: false,
        dep_info: false,
        lisp: false,
    };
    let mut start = 0;
    while start <= text.len() {
        let mut end = start;
        while end < text.len() && text[end] != b',' {
            end += 1;
        }
        let mut kind = &text[start..end];
        let mut eq = 0;
        while eq < kind.len() && kind[eq] != b'=' {
            eq += 1;
        }
        if eq < kind.len() {
            return Err(b"--emit KIND=PATH is not taken; use -o or --out-dir");
        }
        kind = &kind[..eq];
        match kind {
            b"link" => e.link = true,
            b"metadata" => e.metadata = true,
            b"dep-info" => e.dep_info = true,
            b"lisp" => e.lisp = true,
            b"" => {}
            _ => return Err(b"Cap writes link, metadata, dep-info and lisp only (no asm, llvm-ir, llvm-bc, mir or obj)"),
        }
        start = end + 1;
    }
    Ok(e)
}

fn codegen(text: &[u8]) -> Result<bool, &'static [u8]> {
    let mut eq = 0;
    while eq < text.len() && text[eq] != b'=' {
        eq += 1;
    }
    let key = &text[..eq];
    let v: &[u8] = if eq < text.len() {
        &text[eq + 1..]
    } else {
        b""
    };
    match key {
        b"opt-level" => match v {
            b"0" => Ok(false),
            b"1" | b"2" | b"3" | b"s" | b"z" => Ok(true),
            _ => Err(b"opt-level takes 0, 1, 2, 3, s or z"),
        },
        b"debuginfo" | b"codegen-units" | b"incremental" | b"metadata" | b"extra-filename"
        | b"debug-assertions" | b"overflow-checks" | b"strip" | b"embed-bitcode" | b"lto"
        | b"linker" | b"link-arg" | b"link-args" | b"target-feature" | b"target-cpu"
        | b"relocation-model" | b"code-model" | b"prefer-dynamic" | b"save-temps" => Ok(false),
        b"panic" => {
            if v == b"abort" {
                Ok(false)
            } else {
                Err(b"Cap does not unwind: only panic=abort")
            }
        }
        _ => Err(b"Cap does not take this -C option"),
    }
}

fn find_extern(
    system: &mut System,
    line: &Words,
    o: &Options,
    name: &[u8],
    out: &mut [u8; 4096],
) -> usize {
    let mut k = 0;
    while k < o.search_count {
        let mut dir = value(line, o.search[k]);
        let mut eq = 0;
        while eq < dir.len() && dir[eq] != b'=' {
            eq += 1;
        }
        if eq < dir.len() {
            dir = &dir[eq + 1..];
        }
        let parts: [&[u8]; 5] = [dir, b"/lib", name, b".rlib", b""];
        let mut n = 0;
        let mut p = 0;
        while p < parts.len() {
            if n + parts[p].len() > out.len() {
                return 0;
            }
            out[n..n + parts[p].len()].copy_from_slice(parts[p]);
            n += parts[p].len();
            p += 1;
        }
        if system.size(&out[..n]).is_ok() {
            return n;
        }
        k += 1;
    }
    0
}

fn stem_name(root: &[u8], out: &mut [u8; 256]) -> usize {
    let mut start = 0;
    let mut i = 0;
    while i < root.len() {
        if root[i] == b'/' {
            start = i + 1;
        }
        i += 1;
    }
    let file = &root[start..];
    let stem = if file.len() > 3 && &file[file.len() - 3..] == b".rs" {
        &file[..file.len() - 3]
    } else {
        file
    };
    let n = if stem.len() > 256 { 256 } else { stem.len() };
    i = 0;
    while i < n {
        out[i] = if stem[i] == b'-' { b'_' } else { stem[i] };
        i += 1;
    }
    n
}

fn too_long(system: &mut System) -> i32 {
    let _ = system.write(
        File::ERROR,
        b"cap-compat-rustc: the command line is too long\n",
    );
    1
}

const HELP_TEXT_1: &[u8] = b"\
Usage: cap-compat-rustc [OPTIONS] INPUT
Cap rustc-compatible compiler driver (base Rust subset).

Options:
    -h, --help          Show this usage summary
    -V, --version       Print compatibility version banner
    -v, --verbose       Enable verbose output (-vV for detailed version)
    --cfg SPEC          Pass conditional compilation cfg flag
    --check-cfg SPEC    Accepted compatibility flag for cfg checking
    -L [KIND=]PATH      Add library search directory
    -l [KIND=]NAME      Link against library NAME
    --crate-type [bin|lib|rlib]
                        Output crate kind
    --crate-name NAME   Crate name override
    --edition 2021|2024 Rust edition to parse
    --emit [link|metadata|dep-info]
                        Artifact kinds to emit
    --print KIND        Query compiler info (cfg, target-list, sysroot,
                        target-libdir, file-names, crate-name, host-tuple,
                        native-static-libs, calling-conventions); bare
                        --print shows translated Cap commands
    -g                  Enable debug info
    -O                  Enable release optimisation
";

const HELP_TEXT_2: &[u8] = b"\
    -o FILENAME         Output file path
    --out-dir DIR       Output directory
    --explain OPT       Show Cap diagnostic guidance for code OPT
    --test              Compile as a test executable
    --target TARGET     Target triple to compile for
    -A, --allow LINT    Accepted lint flag
    -W, --warn LINT     Accepted lint flag
    -D, --deny LINT     Accepted lint flag
    -F, --forbid LINT   Accepted lint flag
    --cap-lints LEVEL   Accepted lint cap flag
    -C, --codegen OPT[=VAL]
                        Codegen option (opt-level, panic, linker, ...)
    --extern NAME[=PATH]
                        Path to compiled dependency crate
    --sysroot PATH      Sysroot directory override
    --color auto|always|never
                        Diagnostic colour mode
    --error-format human|json|short
                        Diagnostic output format
    --json CONFIG       JSON diagnostic options
    --remap-path-prefix FROM=TO
                        Accepted source path remapping flag
    --temp-dir DIR      Directory for scratch files
";

const VERSION_VERBOSE_TEXT: &[u8] = b"\
rustc 1.85.0 (cap-compat-rustc, Cap toolchain)
binary: cap-compat-rustc
commit-hash: cap-compat
commit-date: 2026-12-21
host: riscv64gc-unknown-linux-gnu
release: 1.85.0
";

fn run_print_kind(
    system: &mut System,
    line: &Words,
    o: &Options,
    directory: &[u8],
    kind: &[u8],
) -> i32 {
    if kind == b"target-list" {
        write_rust_triples(system, File::OUTPUT);
        return 0;
    }
    if kind == b"host-tuple" {
        let _ = system.write(File::OUTPUT, b"riscv64gc-unknown-linux-gnu\n");
        return 0;
    }
    if kind == b"sysroot" {
        let root: &[u8] = if directory.is_empty() {
            b"/usr"
        } else {
            directory
        };
        let _ = system.write(File::OUTPUT, root);
        let _ = system.write(File::OUTPUT, b"\n");
        return 0;
    }
    if kind == b"target-libdir" {
        let root: &[u8] = if directory.is_empty() {
            b"/usr"
        } else {
            directory
        };
        let _ = system.write(File::OUTPUT, root);
        let _ = system.write(File::OUTPUT, b"/lib\n");
        return 0;
    }
    if kind == b"native-static-libs" {
        let _ = system.write(File::ERROR, b"note: native-static-libs: \n");
        return 0;
    }
    if kind == b"calling-conventions" {
        let _ = system.write(File::OUTPUT, b"\"C\"\n\"Rust\"\n\"system\"\n");
        return 0;
    }
    if kind == b"crate-name" || kind == b"file-names" {
        let mut nb = [0u8; 256];
        let name: &[u8] = match o.crate_name {
            Some(v) => value(line, v),
            None => match o.input {
                Some(idx) => {
                    let n = stem_name(line.get(idx), &mut nb);
                    &nb[..n]
                }
                None => b"rust_out",
            },
        };
        if kind == b"crate-name" {
            let _ = system.write(File::OUTPUT, name);
            let _ = system.write(File::OUTPUT, b"\n");
            return 0;
        }
        let library = match o.crate_type {
            Some(v) => {
                let ct = value(line, v);
                ct == b"lib" || ct == b"rlib"
            }
            None => false,
        };
        if library && !o.test {
            let _ = system.write(File::OUTPUT, b"lib");
            let _ = system.write(File::OUTPUT, name);
            let _ = system.write(File::OUTPUT, b".rlib\n");
        } else {
            let _ = system.write(File::OUTPUT, name);
            let _ = system.write(File::OUTPUT, b"\n");
        }
        return 0;
    }
    let triple: &[u8] = match o.target {
        Some(v) => value(line, v),
        None => b"riscv64gc-unknown-linux-gnu",
    };
    let is_rv32 = triple.starts_with(b"riscv32");
    let is_linux = triple.ends_with(b"-linux-gnu") || triple.ends_with(b"-linux-musl");
    let is_musl = triple.ends_with(b"-linux-musl");
    let is_cheriot = triple.ends_with(b"-cheriotrtos");
    let _ = system.write(File::OUTPUT, b"debug_assertions\n");
    let _ = system.write(
        File::OUTPUT,
        if is_rv32 {
            b"target_arch=\"riscv32\"\n"
        } else {
            b"target_arch=\"riscv64\"\n"
        },
    );
    let _ = system.write(File::OUTPUT, b"target_endian=\"little\"\n");
    let _ = system.write(
        File::OUTPUT,
        if is_musl {
            b"target_env=\"musl\"\n"
        } else if is_linux {
            b"target_env=\"gnu\"\n"
        } else {
            b"target_env=\"\"\n"
        },
    );
    if is_linux {
        let _ = system.write(File::OUTPUT, b"target_family=\"unix\"\n");
    }
    let _ = system.write(
        File::OUTPUT,
        if is_linux {
            b"target_os=\"linux\"\n"
        } else if is_cheriot {
            b"target_os=\"cheriotrtos\"\n"
        } else {
            b"target_os=\"none\"\n"
        },
    );
    let _ = system.write(
        File::OUTPUT,
        if is_rv32 {
            b"target_pointer_width=\"32\"\n"
        } else {
            b"target_pointer_width=\"64\"\n"
        },
    );
    if is_linux {
        let _ = system.write(File::OUTPUT, b"unix\n");
    }
    0
}

pub fn run(system: &mut System, line: &Words, directory: &[u8]) -> i32 {
    let mut o = Options::new();
    if let Err(r) = o.parse(line) {
        return refuse(system, Tool::Rustc, line, &r);
    }
    if o.help {
        let ansi = match o.color {
            Some(v) => match value(line, v) {
                b"always" => true,
                b"never" => false,
                b"auto" => system.is_terminal(File::OUTPUT),
                _ => false,
            },
            None => false,
        };
        if ansi {
            let _ = system.write(
                File::OUTPUT,
                b"\x1b[1;32mUsage:\x1b[0m \x1b[1;36mcap-compat-rustc\x1b[0m [OPTIONS] INPUT\n",
            );
            let _ = system.write(File::OUTPUT, &HELP_TEXT_1[40..]);
        } else {
            let _ = system.write(File::OUTPUT, HELP_TEXT_1);
        }
        let _ = system.write(File::OUTPUT, HELP_TEXT_2);
        return 0;
    }
    if o.version_verbose || (o.version && o.verbose) {
        let _ = system.write(File::OUTPUT, VERSION_VERBOSE_TEXT);
        return 0;
    }
    if o.version {
        let _ = system.write(
            File::OUTPUT,
            b"rustc 1.85.0 (cap-compat-rustc, Cap toolchain)\n",
        );
        return 0;
    }
    if let Some(code) = o.explain {
        let _ = system.write(File::OUTPUT, b"Error code ");
        let _ = system.write(File::OUTPUT, value(line, code));
        let _ = system.write(
            File::OUTPUT,
            b": run `cap explain` for Cap diagnostic details.\n",
        );
        return 0;
    }
    if let Some(kind) = o.print_kind {
        return run_print_kind(system, line, &o, directory, value(line, kind));
    }
    let input = match o.input {
        Some(i) => line.get(i),
        None => {
            let _ = system.write(
                File::ERROR,
                b"cap-compat-rustc: error: no input filename given\n",
            );
            return 1;
        }
    };
    let mut library = false;
    if let Some(v) = o.crate_type {
        match value(line, v) {
            b"bin" => {}
            b"lib" | b"rlib" => library = true,
            _ => {
                return refuse(
                    system,
                    Tool::Rustc,
                    line,
                    &Refusal {
                        argument: v.0,
                        reason: b"Cap builds bin, lib and rlib crates only",
                    },
                );
            }
        }
    }
    let mut edition: &[u8] = b"2015";
    if let Some(v) = o.edition {
        edition = value(line, v);
    }
    if edition != b"2021" && edition != b"2024" {
        let _ = system.write(File::ERROR, b"cap-compat-rustc: error: edition ");
        let _ = system.write(File::ERROR, edition);
        let _ = system.write(
            File::ERROR,
            b" is not taken: base Rust is edition 2021 or 2024 (give --edition 2021 or --edition 2024)\n",
        );
        return 1;
    }
    let mut kinds = Emit {
        link: true,
        metadata: false,
        dep_info: false,
        lisp: false,
    };
    if let Some(v) = o.emit {
        kinds = match emit(value(line, v)) {
            Ok(e) => e,
            Err(reason) => {
                return refuse(
                    system,
                    Tool::Rustc,
                    line,
                    &Refusal {
                        argument: v.0,
                        reason,
                    },
                );
            }
        };
    }
    if o.emit_lisp || kinds.lisp {
        let mut nb = [0u8; 256];
        let name: &[u8] = match o.crate_name {
            Some(v) => value(line, v),
            None => {
                let n = stem_name(input, &mut nb);
                &nb[..n]
            }
        };
        let mut c = Commands::new();
        c.add(b"cap-lang-rustc");
        c.arg(b"import");
        c.arg(b"--edition");
        c.arg(edition);
        if let Some(t) = o.temp_dir {
            c.arg(b"--temp-dir");
            c.arg(value(line, t));
        }
        let mut ob = [0u8; 4096];
        let output: &[u8] = match o.output {
            Some(v) => value(line, v),
            None => {
                let dir: &[u8] = match o.out_dir {
                    Some(v) => value(line, v),
                    None => b".",
                };
                let parts: [&[u8]; 4] = [dir, b"/", name, b".lisp"];
                let mut n = 0;
                let mut p = 0;
                while p < parts.len() {
                    if n + parts[p].len() > ob.len() {
                        return too_long(system);
                    }
                    ob[n..n + parts[p].len()].copy_from_slice(parts[p]);
                    n += parts[p].len();
                    p += 1;
                }
                &ob[..n]
            }
        };
        c.arg(b"-o");
        c.arg(output);
        c.arg(input);
        if c.full() {
            return too_long(system);
        }
        if o.print {
            c.write(system);
            return 0;
        }
        return if c.run(system, directory) != 0 { 1 } else { 0 };
    }
    let mut release = o.optimise;
    let mut k = 0;
    while k < o.codegen_count {
        match codegen(value(line, o.codegen[k])) {
            Ok(true) => release = true,
            Ok(false) => {}
            Err(reason) => {
                return refuse(
                    system,
                    Tool::Rustc,
                    line,
                    &Refusal {
                        argument: o.codegen[k].0,
                        reason,
                    },
                );
            }
        }
        k += 1;
    }
    let mut nb = [0u8; 256];
    let name: &[u8] = match o.crate_name {
        Some(v) => value(line, v),
        None => {
            let n = stem_name(input, &mut nb);
            &nb[..n]
        }
    };
    let mut c = Commands::new();
    c.add(b"cap");
    let check = kinds.metadata && !kinds.link;
    c.arg(if check { b"check" } else { b"build" });
    c.arg(b"--crate-type");
    c.arg(if library && !o.test { b"lib" } else { b"bin" });
    c.arg(b"--crate-name");
    c.arg(name);
    c.arg(b"--edition");
    c.arg(edition);
    if release {
        c.arg(b"--release");
    }
    if o.test {
        c.arg(b"--test");
    }
    k = 0;
    while k < o.cfg_count {
        c.arg(b"--cfg");
        c.arg(value(line, o.cfgs[k]));
        k += 1;
    }
    k = 0;
    while k < o.extern_count {
        let given = value(line, o.externs[k]);
        let mut eq = 0;
        while eq < given.len() && given[eq] != b'=' {
            eq += 1;
        }
        if eq < given.len() {
            c.arg(b"--extern");
            c.arg(given);
        } else {
            let mut found = [0u8; 4096];
            let n = find_extern(system, line, &o, given, &mut found);
            if n == 0 {
                let _ = system.write(
                    File::ERROR,
                    b"cap-compat-rustc: error[E0463]: can't find crate for `",
                );
                let _ = system.write(File::ERROR, given);
                let _ = system.write(File::ERROR, b"` (no libNAME.rlib in the -L folders)\n");
                return 1;
            }
            c.arg_joined(&[given, b"=", &found[..n]]);
        }
        k += 1;
    }
    if let Some(v) = o.target {
        let triple = value(line, v);
        match rust_triple(triple) {
            Some((t, environment)) => {
                if !t.target().is_empty() {
                    c.arg(b"--target");
                    c.arg(t.target());
                }
                if let Some(a) = t.abi {
                    c.arg(b"--abi");
                    c.arg(a);
                }
                if let Some(d) = t.allow_draft {
                    c.arg(b"--allow-draft");
                    c.arg(d);
                }
                c.arg(b"--environment");
                c.arg(environment);
            }
            None => {
                return refuse(
                    system,
                    Tool::Rustc,
                    line,
                    &Refusal {
                        argument: v.0,
                        reason: b"Cap has no target for this triple (cap targets lists Cap's)",
                    },
                );
            }
        }
    }
    if let Some(t) = o.temp_dir {
        c.arg(b"--temp-dir");
        c.arg(value(line, t));
    }
    let mut ob = [0u8; 4096];
    let output: &[u8] = match o.output {
        Some(v) => value(line, v),
        None => {
            let dir: &[u8] = match o.out_dir {
                Some(v) => value(line, v),
                None => b".",
            };
            let parts: [&[u8]; 4] = if library && !o.test {
                [dir, b"/lib", name, b".rlib"]
            } else {
                [dir, b"/", name, b""]
            };
            let mut n = 0;
            let mut p = 0;
            while p < parts.len() {
                if n + parts[p].len() > ob.len() {
                    return too_long(system);
                }
                ob[n..n + parts[p].len()].copy_from_slice(parts[p]);
                n += parts[p].len();
                p += 1;
            }
            &ob[..n]
        }
    };
    c.arg(b"-o");
    c.arg(output);
    if kinds.dep_info {
        c.arg(b"--dep-info");
        c.arg_joined(&[output, b".d"]);
    }
    c.arg(input);
    if c.full() {
        return too_long(system);
    }
    if o.print {
        c.write(system);
        return 0;
    }
    if c.run(system, directory) != 0 { 1 } else { 0 }
}
