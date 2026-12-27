// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::color::{CYAN, Color, GREEN, RESET};
use cap_common::system::file::File;
use cap_common::system::system::System;

use crate::commands::Commands;
use crate::flags::{
    Flag, Flags, Refusal, push_color, refuse_as, scan_color, write_error_parts, write_help_colored,
};
use crate::gcc::options::{
    EmitLisp, Value, lisp_dir_path, lisp_sibling_path, parse_emit_lisp_stage, strip_known_suffix,
    value,
};
use cap_common::text::path::{concat, dirname};
use crate::style::Style;
use crate::target::{rust_triple, write_rust_triples};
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
const EMIT_LISP_STAGE: u8 = 26;
const EMIT_LISP_DIR: u8 = 27;
const NO_LISP: u8 = 28;

pub static FLAGS: [Flag; 68] = [
    Flag::new(b"--crate-type=", Style::Joined, CRATE_TYPE),
    Flag::new(b"--crate-type", Style::Separate, CRATE_TYPE),
    Flag::new(b"--crate-name=", Style::Joined, CRATE_NAME),
    Flag::new(b"--crate-name", Style::Separate, CRATE_NAME),
    Flag::new(b"--edition=", Style::Joined, EDITION),
    Flag::new(b"--edition", Style::Separate, EDITION),
    Flag::new(b"--emit=", Style::Joined, EMIT),
    Flag::new(b"--emit", Style::Separate, EMIT),
    Flag::new(b"--emit-lisp", Style::Single, EMIT_LISP),
    Flag::new(b"--emit-lisp=", Style::Joined, EMIT_LISP_STAGE),
    Flag::new(b"--emit-lisp-dir", Style::Separate, EMIT_LISP_DIR),
    Flag::new(b"--emit-lisp-dir=", Style::Joined, EMIT_LISP_DIR),
    Flag::new(b"--no-lisp", Style::Single, NO_LISP),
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
    pub emit_lisp: EmitLisp,
    pub emit_lisp_dir: Option<Value>,
    pub no_lisp: bool,
    pub color: Color,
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
            emit_lisp: EmitLisp::None,
            emit_lisp_dir: None,
            no_lisp: false,
            color: Color::Automatic,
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
                EMIT_LISP => {
                    self.no_lisp = false;
                    if self.emit_lisp == EmitLisp::None {
                        self.emit_lisp = EmitLisp::Default;
                    }
                }
                EMIT_LISP_STAGE => {
                    self.no_lisp = false;
                    match parse_emit_lisp_stage(value(line, at)) {
                        Some(stage) => self.emit_lisp = stage,
                        None => {
                            return Err(Refusal {
                                argument: here,
                                reason: b"--emit-lisp takes source, opt, lowered, asm-opt or all",
                            });
                        }
                    }
                }
                EMIT_LISP_DIR => {
                    self.no_lisp = false;
                    self.emit_lisp_dir = Some(at);
                }
                NO_LISP => {
                    self.no_lisp = true;
                    self.emit_lisp = EmitLisp::None;
                }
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
    asm_lisp: bool,
    obj: bool,
}

fn emit(text: &[u8]) -> Result<Emit, &'static [u8]> {
    let mut e = Emit {
        link: false,
        metadata: false,
        dep_info: false,
        lisp: false,
        asm_lisp: false,
        obj: false,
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
            b"asm-lisp" => e.asm_lisp = true,
            b"obj" => e.obj = true,
            b"" => {}
            _ => return Err(b"Cap writes link, metadata, dep-info, obj, lisp and asm-lisp only (no asm, llvm-ir, llvm-bc or mir)"),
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
    --emit [link|metadata|dep-info|obj|lisp|asm-lisp]
                        Artifact kinds to emit
    --emit-lisp[=STAGE] Emit canonical CAP LISP (source, opt, lowered, asm-opt, all)
    --emit-lisp-dir DIR Mirror emitted .lisp/.s.lisp files under DIR
    --no-lisp           Disable automatic sibling LISP emission on --emit=obj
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

#[allow(clippy::too_many_arguments)]
fn resolve_rustc_lisp(
    system: &mut System,
    line: &Words,
    o: &Options,
    single_direct: bool,
    dir_key: &[u8],
    base_stem: &[u8],
    suf: &[u8],
    buf: &mut [u8; 4096],
) -> usize {
    let n = if single_direct && let Some(ov) = o.output {
        concat(&[value(line, ov)], buf).unwrap_or(0)
    } else if let Some(dv) = o.emit_lisp_dir {
        lisp_dir_path(system, value(line, dv), dir_key, suf, buf)
    } else {
        lisp_sibling_path(base_stem, suf, buf)
    };
    if n > 0 {
        let parent = dirname(&buf[..n]);
        if !parent.is_empty() && parent != b"." && parent != b"/dev" {
            let _ = system.make_directory(parent);
        }
    }
    n
}

fn push_rustc_target(
    c: &mut Commands,
    target_resolved: &Option<(crate::target::Translated, &[u8])>,
) {
    if let Some((t, environment)) = target_resolved {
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
}

pub fn run(system: &mut System, name: &[u8], line: &Words, directory: &[u8]) -> i32 {
    let mut o = Options::new();
    if let Err(r) = o.parse(line) {
        return refuse_as(system, name, scan_color(line), line, &r);
    }
    if o.help {
        let ansi = o.color.enabled(system, File::OUTPUT);
        if ansi {
            let _ = system.write(File::OUTPUT, GREEN);
            let _ = system.write(File::OUTPUT, b"Usage:");
            let _ = system.write(File::OUTPUT, RESET);
            let _ = system.write(File::OUTPUT, b" ");
            let _ = system.write(File::OUTPUT, CYAN);
            let _ = system.write(File::OUTPUT, name);
            let _ = system.write(File::OUTPUT, RESET);
            let _ = system.write(File::OUTPUT, b" [OPTIONS] INPUT\n");
        } else {
            let _ = system.write(File::OUTPUT, b"Usage: ");
            let _ = system.write(File::OUTPUT, name);
            let _ = system.write(File::OUTPUT, b" [OPTIONS] INPUT\n");
        }
        write_help_colored(system, o.color, &HELP_TEXT_1[40..]);
        let _ = system.write(File::OUTPUT, HELP_TEXT_2);
        return 0;
    }
    if o.version_verbose || (o.version && o.verbose) {
        let _ = system.write(File::OUTPUT, VERSION_VERBOSE_TEXT);
        return 0;
    }
    if o.version {
        let _ = system.write(File::OUTPUT, b"rustc 1.85.0 (");
        let _ = system.write(File::OUTPUT, name);
        let _ = system.write(File::OUTPUT, b", Cap toolchain)\n");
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
            write_error_parts(system, name, o.color, b"", &[b"no input filename given"]);
            return 1;
        }
    };
    let mut library = false;
    if let Some(v) = o.crate_type {
        match value(line, v) {
            b"bin" => {}
            b"lib" | b"rlib" => library = true,
            _ => {
                return refuse_as(
                    system,
                    name,
                    o.color,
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
        write_error_parts(
            system,
            name,
            o.color,
            b"",
            &[
                b"edition ",
                edition,
                b" is not taken: base Rust is edition 2021 or 2024 (give --edition 2021 or --edition 2024)",
            ],
        );
        return 1;
    }
    let mut kinds = Emit {
        link: true,
        metadata: false,
        dep_info: false,
        lisp: false,
        asm_lisp: false,
        obj: false,
    };
    if let Some(v) = o.emit {
        kinds = match emit(value(line, v)) {
            Ok(e) => e,
            Err(reason) => {
                return refuse_as(
                    system,
                    name,
                    o.color,
                    line,
                    &Refusal {
                        argument: v.0,
                        reason,
                    },
                );
            }
        };
    }
    let mut release = o.optimise;
    let mut k = 0;
    while k < o.codegen_count {
        match codegen(value(line, o.codegen[k])) {
            Ok(true) => release = true,
            Ok(false) => {}
            Err(reason) => {
                return refuse_as(
                    system,
                    name,
                    o.color,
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
    let crate_name: &[u8] = match o.crate_name {
        Some(v) => value(line, v),
        None => {
            let n = stem_name(input, &mut nb);
            &nb[..n]
        }
    };
    let mut target_resolved: Option<(crate::target::Translated, &[u8])> = None;
    if let Some(v) = o.target {
        let triple = value(line, v);
        match rust_triple(triple) {
            Some(pair) => target_resolved = Some(pair),
            None => {
                return refuse_as(
                    system,
                    name,
                    o.color,
                    line,
                    &Refusal {
                        argument: v.0,
                        reason: b"Cap has no target for this triple (cap targets lists Cap's)",
                    },
                );
            }
        }
    }
    let emit_stage = if o.no_lisp {
        EmitLisp::None
    } else if o.emit_lisp != EmitLisp::None {
        o.emit_lisp
    } else if kinds.obj && !kinds.lisp && !kinds.asm_lisp {
        EmitLisp::All
    } else if o.emit_lisp_dir.is_some() {
        EmitLisp::Default
    } else {
        EmitLisp::None
    };
    let want_source = emit_stage == EmitLisp::Source
        || emit_stage == EmitLisp::All
        || ((kinds.lisp || emit_stage == EmitLisp::Default) && !release);
    let want_opt_as_lisp = (kinds.lisp || emit_stage == EmitLisp::Default) && release;
    let want_opt = emit_stage == EmitLisp::Opt || (emit_stage == EmitLisp::All && release);
    let want_lowered = kinds.asm_lisp
        || emit_stage == EmitLisp::Lowered
        || emit_stage == EmitLisp::All
        || (emit_stage == EmitLisp::AsmOpt && !release);
    let want_asm_opt = emit_stage == EmitLisp::AsmOpt || (emit_stage == EmitLisp::All && release);
    let want_obj = kinds.obj;
    let want_any_lisp = want_source || want_opt_as_lisp || want_opt || want_lowered || want_asm_opt;
    let want_cap_build = if o.emit.is_some() {
        kinds.link || kinds.metadata
    } else {
        !(o.emit_lisp != EmitLisp::None && o.emit_lisp_dir.is_none())
    };
    let artifact_count = (want_source as usize)
        + (want_opt_as_lisp as usize)
        + (want_opt as usize)
        + (want_lowered as usize)
        + (want_asm_opt as usize)
        + (want_obj as usize)
        + (want_cap_build as usize);
    let out_dir: &[u8] = match o.out_dir {
        Some(v) => value(line, v),
        None => b".",
    };
    let temp_dir: &[u8] = match o.temp_dir {
        Some(t) => value(line, t),
        None => out_dir,
    };
    let mut base_buf = [0u8; 4096];
    let base_len = if let Some(v) = o.output {
        let s = strip_known_suffix(value(line, v));
        let n = s.len().min(base_buf.len());
        base_buf[..n].copy_from_slice(&s[..n]);
        n
    } else {
        concat(&[out_dir, b"/", crate_name], &mut base_buf).unwrap_or(0)
    };
    let base_stem = &base_buf[..base_len];

    if want_any_lisp || want_obj {
        let mut src_buf = [0u8; 4096];
        let mut opt_buf = [0u8; 4096];
        let mut low_buf = [0u8; 4096];
        let mut ao_buf = [0u8; 4096];
        let mut obj_buf = [0u8; 4096];
        let mut tmp_raw = [0u8; 4096];
        let mut tmp_opt = [0u8; 4096];
        let mut tmp_s_raw = [0u8; 4096];
        let mut tmp_s_opt = [0u8; 4096];
        let raw_n = concat(&[temp_dir, b"/", crate_name, b".cap.raw.lisp"], &mut tmp_raw).unwrap_or(0);
        let opt_tn = concat(&[temp_dir, b"/", crate_name, b".cap.opt.lisp"], &mut tmp_opt).unwrap_or(0);
        let s_raw_n = concat(&[temp_dir, b"/", crate_name, b".cap.s.raw.lisp"], &mut tmp_s_raw).unwrap_or(0);
        let s_opt_tn = concat(&[temp_dir, b"/", crate_name, b".cap.s.opt.lisp"], &mut tmp_s_opt).unwrap_or(0);
        let single_direct = artifact_count == 1 && o.output.is_some() && o.emit_lisp_dir.is_none();
        let dir_key: &[u8] = if let Some(v) = o.output {
            value(line, v)
        } else {
            crate_name
        };
        let src_n = if want_source {
            resolve_rustc_lisp(
                system,
                line,
                &o,
                single_direct,
                dir_key,
                base_stem,
                b".lisp",
                &mut src_buf,
            )
        } else {
            0
        };
        let opt_n = if want_opt_as_lisp {
            resolve_rustc_lisp(
                system,
                line,
                &o,
                single_direct,
                dir_key,
                base_stem,
                b".lisp",
                &mut opt_buf,
            )
        } else if want_opt {
            resolve_rustc_lisp(
                system,
                line,
                &o,
                single_direct,
                dir_key,
                base_stem,
                b".opt.lisp",
                &mut opt_buf,
            )
        } else {
            0
        };
        let low_n = if want_lowered {
            resolve_rustc_lisp(
                system,
                line,
                &o,
                single_direct,
                dir_key,
                base_stem,
                b".s.lisp",
                &mut low_buf,
            )
        } else {
            0
        };
        let ao_n = if want_asm_opt {
            resolve_rustc_lisp(
                system,
                line,
                &o,
                single_direct,
                dir_key,
                base_stem,
                b".s.opt.lisp",
                &mut ao_buf,
            )
        } else {
            0
        };
        let obj_n = if want_obj {
            let n = if single_direct && let Some(ov) = o.output {
                concat(&[value(line, ov)], &mut obj_buf).unwrap_or(0)
            } else {
                lisp_sibling_path(base_stem, b".o", &mut obj_buf)
            };
            if n > 0 {
                let parent = dirname(&obj_buf[..n]);
                if !parent.is_empty() && parent != b"." && parent != b"/dev" {
                    let _ = system.make_directory(parent);
                }
            }
            n
        } else {
            0
        };
        let mut c = Commands::new();
        let import_out: &[u8] = if src_n > 0 {
            &src_buf[..src_n]
        } else if !release && opt_n > 0 {
            &opt_buf[..opt_n]
        } else {
            &tmp_raw[..raw_n]
        };
        c.add(b"cap-lang-rustc");
        c.arg(b"import");
        push_color(system, o.color, &mut c);
        c.arg(b"--edition");
        c.arg(edition);
        if o.test {
            c.arg(b"--test");
        }
        k = 0;
        while k < o.cfg_count {
            c.arg(b"--cfg");
            c.arg(value(line, o.cfgs[k]));
            k += 1;
        }
        push_rustc_target(&mut c, &target_resolved);
        if let Some(t) = o.temp_dir {
            c.arg(b"--temp-dir");
            c.arg(value(line, t));
        }
        c.arg(b"-o");
        c.arg(import_out);
        c.arg(input);

        let need_src_opt = release && (opt_n > 0 || low_n > 0 || ao_n > 0 || obj_n > 0);
        let cap_lisp_in: &[u8] = if need_src_opt {
            let opt_out: &[u8] = if opt_n > 0 {
                &opt_buf[..opt_n]
            } else {
                &tmp_opt[..opt_tn]
            };
            c.add(b"cap-opt");
            push_color(system, o.color, &mut c);
            c.arg(b"--temp-dir");
            c.arg(temp_dir);
            push_rustc_target(&mut c, &target_resolved);
            c.arg(b"-o");
            c.arg(opt_out);
            c.arg(import_out);
            opt_out
        } else {
            import_out
        };
        let need_lower = low_n > 0 || ao_n > 0 || obj_n > 0;
        if need_lower {
            let low_out: &[u8] = if low_n > 0 {
                &low_buf[..low_n]
            } else {
                &tmp_s_raw[..s_raw_n]
            };
            c.add(b"cap-lisp");
            push_color(system, o.color, &mut c);
            c.arg(b"--temp-dir");
            c.arg(temp_dir);
            push_rustc_target(&mut c, &target_resolved);
            c.arg(b"-o");
            c.arg(low_out);
            c.arg(cap_lisp_in);
            let need_asm_opt = release && (ao_n > 0 || obj_n > 0);
            let asm_in: &[u8] = if need_asm_opt {
                let ao_out: &[u8] = if ao_n > 0 {
                    &ao_buf[..ao_n]
                } else {
                    &tmp_s_opt[..s_opt_tn]
                };
                c.add(b"cap-opt");
                push_color(system, o.color, &mut c);
                c.arg(b"--temp-dir");
                c.arg(temp_dir);
                push_rustc_target(&mut c, &target_resolved);
                c.arg(b"-o");
                c.arg(ao_out);
                c.arg(low_out);
                ao_out
            } else {
                low_out
            };
            if obj_n > 0 {
                c.add(b"cap-as");
                push_color(system, o.color, &mut c);
                c.arg(b"--temp-dir");
                c.arg(temp_dir);
                push_rustc_target(&mut c, &target_resolved);
                c.arg(b"-o");
                c.arg(&obj_buf[..obj_n]);
                c.arg(asm_in);
            }
        }
        if c.full() {
            return too_long(system);
        }
        if o.print {
            c.write(system);
            if !want_cap_build {
                return 0;
            }
        } else {
            let rc = c.run(system, directory);
            let _ = system.remove(&tmp_raw[..raw_n]);
            let _ = system.remove(&tmp_opt[..opt_tn]);
            let _ = system.remove(&tmp_s_raw[..s_raw_n]);
            let _ = system.remove(&tmp_s_opt[..s_opt_tn]);
            if rc != 0 {
                if src_n > 0 {
                    let _ = system.remove(&src_buf[..src_n]);
                }
                if opt_n > 0 {
                    let _ = system.remove(&opt_buf[..opt_n]);
                }
                if low_n > 0 {
                    let _ = system.remove(&low_buf[..low_n]);
                }
                if ao_n > 0 {
                    let _ = system.remove(&ao_buf[..ao_n]);
                }
                if obj_n > 0 {
                    let _ = system.remove(&obj_buf[..obj_n]);
                }
                return 1;
            }
            if !want_cap_build {
                return 0;
            }
        }
    }
    let mut c = Commands::new();
    c.add(b"cap");
    let check = kinds.metadata && !kinds.link;
    c.arg(if check { b"check" } else { b"build" });
    push_color(system, o.color, &mut c);
    c.arg(b"--crate-type");
    c.arg(if library && !o.test { b"lib" } else { b"bin" });
    c.arg(b"--crate-name");
    c.arg(crate_name);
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
                write_error_parts(
                    system,
                    name,
                    o.color,
                    b"E0463",
                    &[
                        b"can't find crate for `",
                        given,
                        b"` (no libNAME.rlib in the -L folders)",
                    ],
                );
                return 1;
            }
            c.arg_joined(&[given, b"=", &found[..n]]);
        }
        k += 1;
    }
    if let Some((t, environment)) = target_resolved {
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
                [dir, b"/lib", crate_name, b".rlib"]
            } else {
                [dir, b"/", crate_name, b""]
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
