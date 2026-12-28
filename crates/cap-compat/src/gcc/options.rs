// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::color::Color;
use cap_common::runtime;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::target::target::Target;

use crate::commands::Commands;
use crate::flags::{
    Flag, Flags, Refusal, parse_diagnostics_color, push_color, refuse_as, scan_color,
    write_error_parts, write_fatal_parts,
};
use crate::gcc::probes::Probes;
use crate::style::Style;
use crate::target::{Translated, clang_triple, translate};
use crate::tool::Tool;
use crate::words::Words;
use cap_common::text::number::decimal;
use cap_common::text::path::concat;
use cap_common::text::path::{basename, dirname};
use cap_common::text::words::one_of;

pub const INPUTS: usize = 256;
pub const PATH: usize = 4096;

const COMPILE: u8 = 1;
const ASSEMBLY: u8 = 2;
const PREPROCESS: u8 = 3;
const OUTPUT: u8 = 4;
const INCLUDE_DIR: u8 = 5;
const DEFINE: u8 = 6;
const UNDEFINE: u8 = 7;
const OPTIMISE: u8 = 8;
const DEBUG: u8 = 9;
const STD: u8 = 10;
const MARCH: u8 = 11;
const MABI: u8 = 12;
const MCMODEL: u8 = 13;
const F: u8 = 14;
const W: u8 = 15;
const LANGUAGE: u8 = 16;
const INCLUDE: u8 = 17;
const DEPS: u8 = 18;
const DEPS_USER: u8 = 19;
const DEPS_MD: u8 = 20;
const DEPS_MMD: u8 = 21;
const DEPS_FILE: u8 = 22;
const DEPS_TARGET: u8 = 23;
const DEPS_QUOTED: u8 = 24;
const DEPS_PHONY: u8 = 25;
const PRINT: u8 = 26;
const AS_VERSION: u8 = 27;
const VERSION: u8 = 28;
const DUMPVERSION: u8 = 29;
const DUMP_MACROS: u8 = 30;
const NO_LINE_MARKERS: u8 = 31;
const IGNORE_TEMPORAL: u8 = 32;
const IGNORE_SPATIAL: u8 = 33;
const TEMP_DIR: u8 = 34;
const NOTHING: u8 = 35;
const M: u8 = 36;
const SYSTEM_DIR: u8 = 37;
const LIBRARY_DIR: u8 = 38;
const LIBRARY: u8 = 39;
const NO_STANDARD: u8 = 40;
const MCPU: u8 = 41;
const NO_START_FILES: u8 = 42;
const NO_DEFAULT_LIBS: u8 = 43;
const CLANG_TARGET: u8 = 44;
const KEEP_COMMENTS: u8 = 45;
const IMACROS: u8 = 46;
const UNDEF: u8 = 47;
const PRINT_FILE_NAME: u8 = 48;
const PRINT_LIBGCC: u8 = 49;
const PRINT_MULTI_DIR: u8 = 50;
const HELP: u8 = 51;
const VERBOSE: u8 = 52;
const DUMPMACHINE: u8 = 53;
const PRINT_MULTIARCH: u8 = 54;
const PRINT_SEARCH_DIRS: u8 = 55;
const PRINT_PROG_NAME: u8 = 56;
const LINK_SHARED: u8 = 57;
const LINK_PIE: u8 = 58;
const LINK_NO_PIE: u8 = 59;
const LINK_RDYNAMIC: u8 = 60;
const LINK_STRIP: u8 = 61;
const LINK_RELOCATABLE: u8 = 62;
const LINK_SCRIPT: u8 = 63;
const LINK_ENTRY: u8 = 64;
const LINK_UNDEF: u8 = 65;
const XLINKER: u8 = 66;
const END_OPTIONS: u8 = 67;
const CHERI_BOUNDS: u8 = 68;
const PARAM: u8 = 69;
const MLLVM: u8 = 70;
const FACTS: u8 = 71;
const FACTS_DIR: u8 = 72;
const EMIT_LISP: u8 = 73;
const COLOR: u8 = 74;
const EMIT_LISP_STAGE: u8 = 75;
const EMIT_LISP_DIR: u8 = 76;
const EMIT_BUILD_MANIFEST: u8 = 77;
const NO_LISP: u8 = 78;
const DEFER_CROSS_TU_WARNINGS: u8 = 79;

pub static FLAGS: [Flag; 96] = [
    Flag::new(b"-c", Style::Single, COMPILE),
    Flag::new(b"-S", Style::Single, ASSEMBLY),
    Flag::new(b"-E", Style::Single, PREPROCESS),
    Flag::new(b"-o", Style::Separate, OUTPUT),
    Flag::new(b"-I", Style::Separate, INCLUDE_DIR),
    Flag::new(b"-isystem", Style::Separate, SYSTEM_DIR),
    Flag::new(b"-D", Style::Separate, DEFINE),
    Flag::new(b"-U", Style::Separate, UNDEFINE),
    Flag::new(b"-O", Style::Joined, OPTIMISE),
    Flag::new(b"-g", Style::Joined, DEBUG),
    Flag::new(b"-std=", Style::Joined, STD),
    Flag::new(b"-march=", Style::Joined, MARCH),
    Flag::new(b"-mabi=", Style::Joined, MABI),
    Flag::new(b"-mcpu=", Style::Joined, MCPU),
    Flag::new(b"--target=", Style::Joined, CLANG_TARGET),
    Flag::new(b"-target", Style::Separate, CLANG_TARGET),
    Flag::new(b"-mcmodel=", Style::Joined, MCMODEL),
    Flag::new(b"-mllvm", Style::Separate, MLLVM),
    Flag::new(b"-m", Style::Joined, M),
    Flag::new(b"-f", Style::Joined, F),
    Flag::new(b"-W", Style::Joined, W),
    Flag::new(b"-x", Style::Separate, LANGUAGE),
    Flag::new(b"-include", Style::Separate, INCLUDE),
    Flag::new(b"-imacros", Style::Separate, IMACROS),
    Flag::new(b"-undef", Style::Single, UNDEF),
    Flag::new(b"--print-file-name=", Style::Joined, PRINT_FILE_NAME),
    Flag::new(b"-print-file-name=", Style::Joined, PRINT_FILE_NAME),
    Flag::new(b"--print-libgcc-file-name", Style::Single, PRINT_LIBGCC),
    Flag::new(b"--print-multi-directory", Style::Single, PRINT_MULTI_DIR),
    Flag::new(b"-M", Style::Single, DEPS),
    Flag::new(b"-MM", Style::Single, DEPS_USER),
    Flag::new(b"-MD", Style::Single, DEPS_MD),
    Flag::new(b"-MMD", Style::Single, DEPS_MMD),
    Flag::new(b"-MF", Style::Separate, DEPS_FILE),
    Flag::new(b"-MT", Style::Separate, DEPS_TARGET),
    Flag::new(b"-MQ", Style::Separate, DEPS_QUOTED),
    Flag::new(b"-MP", Style::Single, DEPS_PHONY),
    Flag::new(b"--print", Style::Single, PRINT),
    Flag::new(b"--as-version", Style::Separate, AS_VERSION),
    Flag::new(b"--version", Style::Single, VERSION),
    Flag::new(b"-dumpversion", Style::Single, DUMPVERSION),
    Flag::new(b"-dumpfullversion", Style::Single, DUMPVERSION),
    Flag::new(b"-dM", Style::Single, DUMP_MACROS),
    Flag::new(b"-C", Style::Single, KEEP_COMMENTS),
    Flag::new(b"-P", Style::Single, NO_LINE_MARKERS),
    Flag::new(b"--ignore-temporal", Style::Single, IGNORE_TEMPORAL),
    Flag::new(b"--ignore-spatial", Style::Single, IGNORE_SPATIAL),
    Flag::new(
        b"--defer-cross-tu-warnings",
        Style::Single,
        DEFER_CROSS_TU_WARNINGS,
    ),
    Flag::new(b"--temp-dir", Style::Separate, TEMP_DIR),
    Flag::new(b"--facts", Style::Separate, FACTS),
    Flag::new(b"--facts-dir", Style::Separate, FACTS_DIR),
    Flag::new(b"--emit-lisp", Style::Single, EMIT_LISP),
    Flag::new(b"--emit-lisp=", Style::Joined, EMIT_LISP_STAGE),
    Flag::new(b"--emit-lisp-dir", Style::Separate, EMIT_LISP_DIR),
    Flag::new(b"--emit-lisp-dir=", Style::Joined, EMIT_LISP_DIR),
    Flag::new(
        b"--emit-build-manifest",
        Style::Separate,
        EMIT_BUILD_MANIFEST,
    ),
    Flag::new(
        b"--emit-build-manifest=",
        Style::Joined,
        EMIT_BUILD_MANIFEST,
    ),
    Flag::new(b"--no-lisp", Style::Single, NO_LISP),
    Flag::new(b"--color=", Style::Joined, COLOR),
    Flag::new(b"--color", Style::Separate, COLOR),
    Flag::new(b"-nostdinc", Style::Single, NOTHING),
    Flag::new(b"-pipe", Style::Single, NOTHING),
    Flag::new(b"-L", Style::Separate, LIBRARY_DIR),
    Flag::new(b"-l", Style::Separate, LIBRARY),
    Flag::new(b"-nostdlib", Style::Single, NO_STANDARD),
    Flag::new(b"-nostartfiles", Style::Single, NO_START_FILES),
    Flag::new(b"-nodefaultlibs", Style::Single, NO_DEFAULT_LIBS),
    Flag::new(b"-static", Style::Single, NOTHING),
    Flag::new(b"-", Style::Single, NOTHING),
    Flag::new(b"--help", Style::Single, HELP),
    Flag::new(b"-v", Style::Single, VERBOSE),
    Flag::new(b"-dumpmachine", Style::Single, DUMPMACHINE),
    Flag::new(b"-print-libgcc-file-name", Style::Single, PRINT_LIBGCC),
    Flag::new(b"-print-multiarch", Style::Single, PRINT_MULTIARCH),
    Flag::new(b"-print-search-dirs", Style::Single, PRINT_SEARCH_DIRS),
    Flag::new(b"-print-prog-name=", Style::Joined, PRINT_PROG_NAME),
    Flag::new(b"-w", Style::Single, NOTHING),
    Flag::new(b"-pedantic", Style::Single, NOTHING),
    Flag::new(b"-pedantic-errors", Style::Single, NOTHING),
    Flag::new(b"-pthread", Style::Single, NOTHING),
    Flag::new(b"-shared", Style::Single, LINK_SHARED),
    Flag::new(b"-pie", Style::Single, LINK_PIE),
    Flag::new(b"-no-pie", Style::Single, LINK_NO_PIE),
    Flag::new(b"-rdynamic", Style::Single, LINK_RDYNAMIC),
    Flag::new(b"-s", Style::Single, LINK_STRIP),
    Flag::new(b"-r", Style::Single, LINK_RELOCATABLE),
    Flag::new(b"-T", Style::Separate, LINK_SCRIPT),
    Flag::new(b"-e", Style::Separate, LINK_ENTRY),
    Flag::new(b"-u", Style::Separate, LINK_UNDEF),
    Flag::new(b"-Xlinker", Style::Separate, XLINKER),
    Flag::new(b"-iquote", Style::Separate, INCLUDE_DIR),
    Flag::new(b"-idirafter", Style::Separate, INCLUDE_DIR),
    Flag::new(b"--sysroot=", Style::Joined, NOTHING),
    Flag::new(b"-cheri-bounds=", Style::Joined, CHERI_BOUNDS),
    Flag::new(b"--param", Style::Separate, PARAM),
    Flag::new(b"--", Style::Single, END_OPTIONS),
];

static F_PASSED: [&[u8]; 5] = [
    b"wrapv",
    b"no-strict-aliasing",
    b"unsigned-char",
    b"signed-char",
    b"short-wchar",
];

static F_TRUE: [&[u8]; 60] = [
    b"no-common",
    b"common",
    b"no-PIE",
    b"no-pie",
    b"PIE",
    b"pie",
    b"no-PIC",
    b"no-pic",
    b"PIC",
    b"pic",
    b"no-optimize-sibling-calls",
    b"no-zero-initialized-in-bss",
    b"zero-initialized-in-bss",
    b"no-stack-protector",
    b"stack-protector",
    b"stack-protector-strong",
    b"stack-protector-all",
    b"hardened",
    b"trivial-auto-var-init=zero",
    b"trivial-auto-var-init=pattern",
    b"stack-usage",
    b"save-optimization-record",
    b"no-asynchronous-unwind-tables",
    b"no-unwind-tables",
    b"no-delete-null-pointer-checks",
    b"no-builtin",
    b"no-builtin-wcslen",
    b"no-reorder-functions",
    b"no-reorder-blocks",
    b"no-ipa-cp-clone",
    b"no-partial-inlining",
    b"no-inline-functions-called-once",
    b"no-tree-loop-im",
    b"no-allow-store-data-races",
    b"no-stack-clash-protection",
    b"stack-clash-protection",
    b"no-var-tracking-assignments",
    b"no-strict-overflow",
    b"no-defer-pop",
    b"no-printf-return-value",
    b"color-diagnostics",
    b"no-color-diagnostics",
    b"no-exceptions",
    b"exceptions",
    b"no-rtti",
    b"rtti",
    b"strict-aliasing",
    b"no-lto",
    b"ms-extensions",
    b"omit-frame-pointer",
    b"no-omit-frame-pointer",
    b"no-stack-check",
    b"conserve-stack",
    b"verbose-asm",
    b"dollars-in-identifiers",
    b"no-dollars-in-identifiers",
    b"strict-flex-arrays=3",
    b"spatial-safety=1",
    b"spatial-safety=2",
    b"spatial-safety=3",
];

static M_TRUE: [&[u8]; 14] = [
    b"no-save-restore",
    b"no-relax",
    b"relax",
    b"strict-align",
    b"no-strict-align",
    b"scalar-strict-align",
    b"no-scalar-strict-align",
    b"vector-strict-align",
    b"no-vector-strict-align",
    b"zilsd-word-align",
    b"zilsd-strict-align",
    b"cf-branch-label-scheme=unlabeled",
    b"cf-branch-label-scheme=func-sig",
    b"small-data-limit=0",
];

static STANDARDS: [&[u8]; 8] = [
    b"c99", b"gnu99", b"c11", b"gnu11", b"c17", b"gnu17", b"c++23", b"gnu++23",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Preprocess,
    Assembly,
    Compile,
    Link,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EmitLisp {
    None,
    Default,
    Source,
    Opt,
    Lowered,
    AsmOpt,
    All,
}

pub fn parse_emit_lisp_stage(v: &[u8]) -> Option<EmitLisp> {
    match v {
        b"source" => Some(EmitLisp::Source),
        b"opt" => Some(EmitLisp::Opt),
        b"lowered" => Some(EmitLisp::Lowered),
        b"asm-opt" => Some(EmitLisp::AsmOpt),
        b"all" => Some(EmitLisp::All),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Language {
    C,
    Cxx,
    Assembler,
    AssemblerCpp,
    Object,
    WholeArchive,
    NoWholeArchive,
}

pub type Value = (usize, usize);

pub fn given(line: &Words, v: Option<Value>) -> Option<&[u8]> {
    if let Some(v) = v {
        return Some(value(line, v));
    }
    None
}

pub fn value(line: &Words, v: Value) -> &[u8] {
    let w = line.get(v.0);
    if v.1 > w.len() { b"" } else { &w[v.1..] }
}

pub struct Options {
    pub tool: Tool,
    pub mode: Mode,
    pub output: Option<Value>,
    inputs: [usize; INPUTS],
    languages: [Language; INPUTS],
    input_count: usize,
    pub cc: Words,
    pub link: Words,
    pub target: Option<Value>,
    pub abi: Option<Value>,
    pub cpu: Option<Value>,
    pub triple: Option<Value>,
    pub model: Option<Value>,
    pub optimise: bool,
    pub opt_size: bool,
    pub opt_oz: bool,
    pub lto: bool,
    pub save_restore: bool,
    pub no_save_restore: bool,
    pub ignore_temporal: bool,
    pub ignore_spatial: bool,
    pub defer_cross_tu_warnings: bool,
    pub function_sections: bool,
    pub data_sections: bool,
    pub min_function_alignment: Option<Value>,
    pub patchable_function_entry: Option<Value>,
    pub shadow_call_stack: bool,
    pub sanitize_kcfi: bool,
    pub sanitize_cov_trace_pc: bool,
    pub no_cap_table_relocs: bool,
    pub cheri_bounds: Option<Value>,
    pub freestanding: bool,
    pub temp_dir: Option<Value>,
    pub facts: Option<Value>,
    pub facts_dir: Option<Value>,
    pub emit_lisp: EmitLisp,
    pub emit_lisp_dir: Option<Value>,
    pub build_manifest: Option<Value>,
    pub no_lisp: bool,
    pub print: bool,
    pub version: Option<Value>,
    pub probe_version: bool,
    pub probe_dumpversion: bool,
    pub probe_dumpmachine: bool,
    pub probe_as_version: bool,
    pub probe_file_name: Option<Value>,
    pub probe_libgcc: bool,
    pub probe_multi_dir: bool,
    pub probe_multiarch: bool,
    pub probe_search_dirs: bool,
    pub probe_prog_name: Option<Value>,
    pub help: bool,
    pub color: Color,
    pub verbose: bool,
    pub dump_macros: bool,
    pub deps_only: bool,
    pub deps_too: bool,
    pub deps_file: Option<Value>,
    pub deps_phony: bool,
    targets: [(Value, bool); 16],
    target_count: usize,
    pub start_files: bool,
    pub default_libs: bool,
    next_language: Option<Language>,
    link_expects_arg: bool,
}

fn language_of(path: &[u8], cxx: bool) -> Language {
    let mut dot = path.len();
    let mut i = path.len();
    while i > 0 {
        i -= 1;
        if path[i] == b'.' {
            dot = i;
            break;
        }
        if path[i] == b'/' {
            break;
        }
    }
    let s = &path[dot..];
    if s == b".c" || s == b".i" || s == b".h" {
        if cxx { Language::Cxx } else { Language::C }
    } else if s == b".cc" || s == b".cpp" || s == b".cxx" || s == b".C" || s == b".c++" {
        Language::Cxx
    } else if s == b".s" {
        Language::Assembler
    } else if s == b".S" || s == b".sx" {
        Language::AssemblerCpp
    } else if s == b".o" || s == b".obj" || s == b".a" || s == b".so" {
        Language::Object
    } else if cxx {
        Language::Cxx
    } else {
        Language::C
    }
}

impl Options {
    pub fn new(tool: Tool) -> Options {
        Options {
            tool,
            mode: Mode::Link,
            output: None,
            inputs: [0; INPUTS],
            languages: [Language::C; INPUTS],
            input_count: 0,
            cc: Words::new(),
            link: Words::new(),
            target: None,
            abi: None,
            cpu: None,
            triple: None,
            model: None,
            optimise: false,
            opt_size: false,
            opt_oz: false,
            lto: false,
            save_restore: false,
            no_save_restore: false,
            ignore_temporal: false,
            ignore_spatial: false,
            defer_cross_tu_warnings: false,
            function_sections: false,
            data_sections: false,
            min_function_alignment: None,
            patchable_function_entry: None,
            shadow_call_stack: false,
            sanitize_kcfi: false,
            sanitize_cov_trace_pc: false,
            no_cap_table_relocs: false,
            cheri_bounds: None,
            freestanding: false,
            temp_dir: None,
            facts: None,
            facts_dir: None,
            emit_lisp: EmitLisp::None,
            emit_lisp_dir: None,
            build_manifest: None,
            no_lisp: false,
            print: false,
            version: None,
            probe_version: false,
            probe_dumpversion: false,
            probe_dumpmachine: false,
            probe_as_version: false,
            probe_file_name: None,
            probe_libgcc: false,
            probe_multi_dir: false,
            probe_multiarch: false,
            probe_search_dirs: false,
            probe_prog_name: None,
            help: false,
            color: Color::Automatic,
            verbose: false,
            dump_macros: false,
            deps_only: false,
            deps_too: false,
            deps_file: None,
            deps_phony: false,
            targets: [((0, 0), false); 16],
            target_count: 0,
            start_files: true,
            default_libs: true,
            next_language: None,
            link_expects_arg: false,
        }
    }

    pub fn input_count(&self) -> usize {
        self.input_count
    }

    pub fn input(&self, k: usize) -> (usize, Language) {
        (self.inputs[k], self.languages[k])
    }

    pub fn targets(&self) -> &[(Value, bool)] {
        &self.targets[..self.target_count]
    }

    fn add_input(&mut self, line: &Words, index: usize) -> Result<(), Refusal> {
        if self.input_count == INPUTS {
            return Err(Refusal {
                argument: index,
                reason: b"more than 256 input files",
            });
        }
        let cxx = self.tool.is_cxx();
        let l = match self.next_language {
            Some(l) => l,
            None => language_of(line.get(index), cxx),
        };
        self.inputs[self.input_count] = index;
        self.languages[self.input_count] = l;
        self.input_count += 1;
        Ok(())
    }

    fn cc2(&mut self, a: &[u8], b: &[u8]) -> bool {
        self.cc.add(a) && self.cc.add(b)
    }

    pub fn parse(&mut self, line: &Words) -> Result<(), Refusal> {
        let flags = Flags::new(&FLAGS);
        let mut end_of_options = false;
        let mut i = 0;
        while i < line.count() {
            let a = line.get(i);
            let here = i;
            i += 1;
            if self.link_expects_arg {
                self.link_expects_arg = false;
                if !self.link.add(a) {
                    return Err(Refusal {
                        argument: here,
                        reason: b"the command line is too long",
                    });
                }
                continue;
            }
            if end_of_options || a.is_empty() || a[0] != b'-' || a == b"-" {
                self.add_input(line, here)?;
                continue;
            }
            let found = match flags.find(a) {
                Some(f) => f,
                None => {
                    return Err(Refusal {
                        argument: here,
                        reason: b"",
                    });
                }
            };
            if found.flag.id == END_OPTIONS {
                end_of_options = true;
                continue;
            }
            let mut value_index = here;
            let mut value_at = found.at;
            if found.next {
                if i == line.count() {
                    return Err(Refusal {
                        argument: here,
                        reason: b"a value is missing",
                    });
                }
                value_index = i;
                value_at = 0;
                i += 1;
            }
            let full = self.flag(line, found.flag.id, here, value_index, value_at)?;
            if !full {
                return Err(Refusal {
                    argument: here,
                    reason: b"the command line is too long",
                });
            }
        }
        if let Err(reason) = translated(self, line) {
            let mut argument = 0;
            if let Some(v) = self.target {
                argument = v.0;
            }
            if let Some(v) = self.abi {
                argument = v.0;
            }
            if let Some(v) = self.cpu {
                argument = v.0;
            }
            if let Some(v) = self.triple {
                argument = v.0;
            }
            return Err(Refusal { argument, reason });
        }
        Ok(())
    }

    fn flag(
        &mut self,
        line: &Words,
        id: u8,
        here: usize,
        vi: usize,
        va: usize,
    ) -> Result<bool, Refusal> {
        let a = line.get(here);
        let mut v_buffer = [0u8; PATH];
        let v_full = line.get(vi);
        let vn = v_full.len() - va;
        if vn > PATH {
            return Err(Refusal {
                argument: here,
                reason: b"a value is too long",
            });
        }
        v_buffer[..vn].copy_from_slice(&v_full[va..]);
        let v = &v_buffer[..vn];
        let at: Value = (vi, va);
        Ok(match id {
            COMPILE => {
                self.mode = Mode::Compile;
                true
            }
            ASSEMBLY => {
                if self.mode != Mode::Preprocess {
                    self.mode = Mode::Assembly;
                }
                true
            }
            PREPROCESS => {
                self.mode = Mode::Preprocess;
                true
            }
            OUTPUT => {
                self.output = Some(at);
                true
            }
            INCLUDE_DIR | SYSTEM_DIR => self.cc2(b"-I", v),
            DEFINE => self.cc2(b"-D", v),
            UNDEFINE => self.cc2(b"-U", v),
            OPTIMISE => {
                if v == b"fast" {
                    return Err(Refusal {
                        argument: here,
                        reason: b"Cap keeps IEEE floating point (no -Ofast)",
                    });
                }
                if !(v.is_empty()
                    || v == b"0"
                    || v == b"1"
                    || v == b"2"
                    || v == b"3"
                    || v == b"s"
                    || v == b"z"
                    || v == b"g")
                {
                    return Err(Refusal {
                        argument: here,
                        reason: b"",
                    });
                }
                self.optimise = !(v == b"0" || v == b"g");
                self.opt_size = v == b"s" || v == b"z";
                self.opt_oz = v == b"z";
                true
            }
            DEBUG => {
                if !(v.is_empty()
                    || v == b"0"
                    || v == b"1"
                    || v == b"2"
                    || v == b"3"
                    || v.starts_with(b"dwarf"))
                {
                    return Err(Refusal {
                        argument: here,
                        reason: b"",
                    });
                }
                true
            }
            STD => {
                if !one_of(v, &STANDARDS) {
                    return Err(Refusal {
                        argument: here,
                        reason: b"this C dialect is not one cap-lang-cc reads",
                    });
                }
                self.cc2(b"-std", v)
            }
            MARCH => {
                if v == b"native" {
                    return Err(Refusal {
                        argument: here,
                        reason: b"Cap requires explicit RISC-V -march (no -march=native)",
                    });
                }
                self.target = Some(at);
                true
            }
            MABI => {
                self.abi = Some(at);
                true
            }
            MCPU => {
                self.cpu = Some(at);
                true
            }
            KEEP_COMMENTS => self.cc.add(a),
            CLANG_TARGET => {
                self.triple = Some(at);
                true
            }
            MCMODEL => {
                if v != b"medlow" && v != b"medany" && v != b"medium" {
                    return Err(Refusal {
                        argument: here,
                        reason: b"Cap's code models are medlow and medany",
                    });
                }
                self.model = Some(at);
                true
            }
            M => {
                if v == b"save-restore" {
                    self.save_restore = true;
                    self.no_save_restore = false;
                    return Ok(true);
                }
                if v == b"no-save-restore" {
                    self.save_restore = false;
                    self.no_save_restore = true;
                    return Ok(true);
                }
                if !(one_of(v, &M_TRUE) || v.starts_with(b"tune=") || v.starts_with(b"cheri-")) {
                    return Err(Refusal {
                        argument: here,
                        reason: b"",
                    });
                }
                true
            }
            CHERI_BOUNDS => {
                if v != b"conservative"
                    && v != b"subobject-safe"
                    && v != b"subobject-safe-strict"
                    && v != b"aggressive"
                    && v != b"very-aggressive"
                {
                    return Err(Refusal {
                        argument: here,
                        reason: b"unknown -cheri-bounds mode",
                    });
                }
                self.cheri_bounds = Some(at);
                true
            }
            PARAM => {
                if v.starts_with(b"asan-") {
                    return Ok(true);
                }
                return Err(Refusal {
                    argument: here,
                    reason: b"unknown --param",
                });
            }
            MLLVM => {
                if v == b"--no-cap-table-relocs" || v == b"-no-cap-table-relocs" {
                    self.no_cap_table_relocs = true;
                    return Ok(true);
                }
                return Err(Refusal {
                    argument: here,
                    reason: b"unknown -mllvm option",
                });
            }
            F => {
                if v == b"fast-math" {
                    return Err(Refusal {
                        argument: here,
                        reason: b"Cap keeps IEEE floating point (no -ffast-math)",
                    });
                }
                if v == b"no-strict-overflow" {
                    return Ok(self.cc.add(b"-fwrapv"));
                }
                if v == b"function-sections" {
                    self.function_sections = true;
                    return Ok(true);
                }
                if v == b"no-function-sections" {
                    self.function_sections = false;
                    return Ok(true);
                }
                if v == b"data-sections" {
                    self.data_sections = true;
                    return Ok(true);
                }
                if v == b"no-data-sections" {
                    self.data_sections = false;
                    return Ok(true);
                }
                if v == b"lto" || v.starts_with(b"lto=") {
                    self.lto = true;
                    return Ok(true);
                }
                if v == b"no-lto" {
                    self.lto = false;
                    return Ok(true);
                }
                if v == b"freestanding" {
                    self.freestanding = true;
                    return Ok(true);
                }
                if v.starts_with(b"min-function-alignment=") {
                    let arg = &v[23..];
                    if is_pow2_digits(arg) {
                        self.min_function_alignment = Some((vi, va + 23));
                        return Ok(true);
                    }
                    return Err(Refusal {
                        argument: here,
                        reason: b"bad -fmin-function-alignment value",
                    });
                }
                if v.starts_with(b"patchable-function-entry=") {
                    let arg = &v[25..];
                    if is_patchable_spec(arg) {
                        self.patchable_function_entry = Some((vi, va + 25));
                        return Ok(true);
                    }
                    return Err(Refusal {
                        argument: here,
                        reason: b"bad -fpatchable-function-entry value",
                    });
                }
                if v.starts_with(b"sanitize=") {
                    let list = &v[9..];
                    if self.apply_sanitize_list(list, true) {
                        return Ok(true);
                    }
                    return Err(Refusal {
                        argument: here,
                        reason: b"",
                    });
                }
                if v.starts_with(b"no-sanitize=") {
                    let list = &v[12..];
                    if self.apply_sanitize_list(list, false) {
                        return Ok(true);
                    }
                    return Err(Refusal {
                        argument: here,
                        reason: b"",
                    });
                }
                if v.starts_with(b"sanitize-coverage=") {
                    let list = &v[18..];
                    if list == b"trace-pc" || list == b"trace-cmp" {
                        if list == b"trace-pc" {
                            self.sanitize_cov_trace_pc = true;
                        }
                        return Ok(true);
                    }
                    return Err(Refusal {
                        argument: here,
                        reason: b"",
                    });
                }
                if v.starts_with(b"no-sanitize-coverage=") {
                    self.sanitize_cov_trace_pc = false;
                    return Ok(true);
                }
                if v == b"sanitize-undefined-trap-on-error"
                    || v.starts_with(b"sanitize-trap=")
                    || v.starts_with(b"sanitize-recover=")
                    || v.starts_with(b"asan-shadow-offset=")
                    || v == b"sanitize-cfi-icall-experimental-normalize-integers"
                    || v == b"sanitize-kcfi-arity"
                {
                    return Ok(true);
                }
                if v == b"color-diagnostics" || v == b"diagnostics-color" {
                    self.color = Color::Always;
                    return Ok(true);
                }
                if v == b"no-color-diagnostics" {
                    self.color = Color::Never;
                    return Ok(true);
                }
                if v.starts_with(b"diagnostics-color=") {
                    if let Some(c) = parse_diagnostics_color(&v[18..]) {
                        self.color = c;
                        return Ok(true);
                    }
                    return Err(Refusal {
                        argument: here,
                        reason: b"-fdiagnostics-color takes auto, always or never",
                    });
                }
                if one_of(v, &F_PASSED) {
                    return Ok(self.cc.add(a));
                }
                if one_of(v, &F_TRUE)
                    || v.starts_with(b"no-builtin-")
                    || v.starts_with(b"macro-prefix-map=")
                    || v.starts_with(b"visibility=")
                    || v.starts_with(b"use-ld=")
                {
                    return Ok(true);
                }
                return Err(Refusal {
                    argument: here,
                    reason: b"",
                });
            }
            W => self.warning(here, va, v)?,
            LANGUAGE => {
                self.next_language = if v == b"c" {
                    Some(Language::C)
                } else if v == b"c++" {
                    Some(Language::Cxx)
                } else if v == b"assembler" {
                    Some(Language::Assembler)
                } else if v == b"assembler-with-cpp" {
                    Some(Language::AssemblerCpp)
                } else if v == b"none" {
                    None
                } else {
                    return Err(Refusal {
                        argument: here,
                        reason: b"",
                    });
                };
                true
            }
            INCLUDE | IMACROS => self.cc2(b"-include", v),
            UNDEF => self.cc.add(b"-undef"),
            PRINT_FILE_NAME => {
                self.probe_file_name = Some(at);
                true
            }
            PRINT_LIBGCC => {
                self.probe_libgcc = true;
                true
            }
            PRINT_MULTI_DIR => {
                self.probe_multi_dir = true;
                true
            }
            DEPS | DEPS_USER => {
                self.deps_only = true;
                true
            }
            DEPS_MD | DEPS_MMD => {
                self.deps_too = true;
                true
            }
            DEPS_FILE => {
                self.deps_file = Some(at);
                true
            }
            DEPS_TARGET | DEPS_QUOTED => {
                if self.target_count == 16 {
                    return Ok(false);
                }
                self.targets[self.target_count] = (at, id == DEPS_QUOTED);
                self.target_count += 1;
                true
            }
            DEPS_PHONY => {
                self.deps_phony = true;
                true
            }
            PRINT => {
                self.print = true;
                true
            }
            AS_VERSION => {
                self.version = Some(at);
                true
            }
            VERSION => {
                self.probe_version = true;
                true
            }
            DUMPVERSION => {
                self.probe_dumpversion = true;
                true
            }
            DUMP_MACROS => {
                self.dump_macros = true;
                true
            }
            IGNORE_TEMPORAL => {
                self.ignore_temporal = true;
                true
            }
            IGNORE_SPATIAL => {
                self.ignore_spatial = true;
                true
            }
            DEFER_CROSS_TU_WARNINGS => {
                self.defer_cross_tu_warnings = true;
                true
            }
            TEMP_DIR => {
                self.temp_dir = Some(at);
                true
            }
            FACTS => {
                self.facts = Some(at);
                true
            }
            FACTS_DIR => {
                self.facts_dir = Some(at);
                true
            }
            EMIT_LISP => {
                self.no_lisp = false;
                if self.emit_lisp == EmitLisp::None {
                    self.emit_lisp = EmitLisp::Default;
                }
                true
            }
            EMIT_LISP_STAGE => {
                self.no_lisp = false;
                match parse_emit_lisp_stage(v) {
                    Some(stage) => self.emit_lisp = stage,
                    None => {
                        return Err(Refusal {
                            argument: here,
                            reason: b"--emit-lisp takes source, opt, lowered, asm-opt or all",
                        });
                    }
                }
                true
            }
            EMIT_LISP_DIR => {
                self.no_lisp = false;
                self.emit_lisp_dir = Some(at);
                true
            }
            EMIT_BUILD_MANIFEST => {
                self.build_manifest = Some(at);
                true
            }
            NO_LISP => {
                self.no_lisp = true;
                self.emit_lisp = EmitLisp::None;
                true
            }
            COLOR => {
                match Color::parse(v) {
                    Some(c) => self.color = c,
                    None => {
                        return Err(Refusal {
                            argument: here,
                            reason: b"--color takes auto, always or never",
                        });
                    }
                }
                true
            }
            LIBRARY_DIR => self.link.add(b"-L") && self.link.add(v),
            LIBRARY => self.link.add(b"-l") && self.link.add(v),
            NO_STANDARD => {
                self.start_files = false;
                self.default_libs = false;
                true
            }
            NO_START_FILES => {
                self.start_files = false;
                true
            }
            NO_DEFAULT_LIBS => {
                self.default_libs = false;
                true
            }
            HELP => {
                self.help = true;
                true
            }
            VERBOSE => {
                self.verbose = true;
                true
            }
            DUMPMACHINE => {
                self.probe_dumpmachine = true;
                true
            }
            PRINT_MULTIARCH => {
                self.probe_multiarch = true;
                true
            }
            PRINT_SEARCH_DIRS => {
                self.probe_search_dirs = true;
                true
            }
            PRINT_PROG_NAME => {
                self.probe_prog_name = Some(at);
                true
            }
            LINK_SHARED => {
                self.start_files = false;
                self.link.add(b"-shared")
            }
            LINK_PIE => self.link.add(b"-pie"),
            LINK_NO_PIE => self.link.add(b"--no-pie"),
            LINK_RDYNAMIC => self.link.add(b"--export-dynamic"),
            LINK_STRIP => self.link.add(b"-s"),
            LINK_RELOCATABLE => {
                self.start_files = false;
                self.default_libs = false;
                self.link.add(b"-r")
            }
            LINK_SCRIPT => self.link.add(b"-T") && self.link.add(v),
            LINK_ENTRY => self.link.add(b"-e") && self.link.add(v),
            LINK_UNDEF => self.link.add(b"-u") && self.link.add(v),
            XLINKER => self.link.add(v),
            _ => true,
        })
    }

    fn warning(&mut self, here: usize, va: usize, v: &[u8]) -> Result<bool, Refusal> {
        if v.starts_with(b"p,") {
            let rest = &v[2..];
            let skip = if rest.starts_with(b"-MD,") {
                4
            } else if rest.starts_with(b"-MMD,") {
                5
            } else {
                return Err(Refusal {
                    argument: here,
                    reason: b"",
                });
            };
            self.deps_too = true;
            self.deps_file = Some((here, va + 2 + skip));
            return Ok(true);
        }
        if v.starts_with(b"a,") {
            let rest = &v[2..];
            if rest == b"--version" {
                self.probe_as_version = true;
                return Ok(true);
            }
            if rest == b"-mno-relax" || rest == b"--fatal-warnings" {
                return Ok(true);
            }
            return Err(Refusal {
                argument: here,
                reason: b"",
            });
        }
        if v.starts_with(b"l,") {
            let rest = &v[2..];
            let mut from = 0;
            let mut k = 0;
            let mut last_part: &[u8] = b"";
            while k <= rest.len() {
                if k == rest.len() || rest[k] == b',' {
                    let part = &rest[from..k];
                    last_part = part;
                    if part == b"--whole-archive" || part == b"--no-whole-archive" {
                        if self.input_count == INPUTS {
                            return Err(Refusal {
                                argument: here,
                                reason: b"too many input files",
                            });
                        }
                        self.inputs[self.input_count] = here;
                        self.languages[self.input_count] = if part == b"--whole-archive" {
                            Language::WholeArchive
                        } else {
                            Language::NoWholeArchive
                        };
                        self.input_count += 1;
                    } else if !self.link.add(part) {
                        return Err(Refusal {
                            argument: here,
                            reason: b"the command line is too long",
                        });
                    }
                    from = k + 1;
                }
                k += 1;
            }
            if last_part == b"-T" || last_part == b"-u" || last_part == b"-e" || last_part == b"-z"
            {
                self.link_expects_arg = true;
            }
            return Ok(true);
        }
        Ok(true)
    }
}

pub fn strip_known_suffix(path: &[u8]) -> &[u8] {
    let base = basename(path);
    let dir_len = path.len() - base.len();
    let suffixes: [&[u8]; 17] = [
        b".s.opt.lisp",
        b".opt.lisp",
        b".s.lisp",
        b".cap.o",
        b".lisp",
        b".rlib",
        b".obj",
        b".cpp",
        b".cxx",
        b".c++",
        b".cc",
        b".sx",
        b".o",
        b".s",
        b".S",
        b".c",
        b".i",
    ];
    let mut k = 0;
    while k < suffixes.len() {
        let s = suffixes[k];
        if base.len() > s.len() && &base[base.len() - s.len()..] == s {
            return &path[..dir_len + base.len() - s.len()];
        }
        k += 1;
    }
    if base.len() > 2 && (&base[base.len() - 2..] == b".h" || &base[base.len() - 2..] == b".C") {
        return &path[..dir_len + base.len() - 2];
    }
    path
}

pub fn lisp_sibling_path(base: &[u8], suffix: &[u8], out: &mut [u8; PATH]) -> usize {
    let stem = strip_known_suffix(base);
    let n = stem.len() + suffix.len();
    if n > PATH {
        return 0;
    }
    out[..stem.len()].copy_from_slice(stem);
    out[stem.len()..n].copy_from_slice(suffix);
    n
}

pub fn lisp_dir_path(
    system: &mut System,
    dir: &[u8],
    key: &[u8],
    suffix: &[u8],
    out: &mut [u8; PATH],
) -> usize {
    let mut dlen = dir.len();
    while dlen > 1 && dir[dlen - 1] == b'/' {
        dlen -= 1;
    }
    if dlen == 0 || dlen + 1 >= PATH {
        return 0;
    }
    out[..dlen].copy_from_slice(&dir[..dlen]);
    let mut n = dlen;
    if out[n - 1] != b'/' {
        out[n] = b'/';
        n += 1;
    }
    let trimmed = strip_known_suffix(key);
    let mut i = 0usize;
    while i < trimmed.len()
        && (trimmed[i] == b'/' || (trimmed[i] == b'.' && i + 1 < trimmed.len() && trimmed[i + 1] == b'/'))
    {
        if trimmed[i] == b'/' {
            i += 1;
        } else {
            i += 2;
        }
    }
    let start_n = n;
    let mut wrote_any = false;
    while i < trimmed.len() {
        while i < trimmed.len() && trimmed[i] == b'/' {
            i += 1;
        }
        if i >= trimmed.len() {
            break;
        }
        let seg_start = i;
        while i < trimmed.len() && trimmed[i] != b'/' {
            i += 1;
        }
        let seg = &trimmed[seg_start..i];
        if seg == b"." {
            continue;
        }
        if wrote_any {
            if n + 1 >= PATH {
                return 0;
            }
            out[n] = b'/';
            n += 1;
        }
        let piece: &[u8] = if seg == b".." { b"_" } else { seg };
        if n + piece.len() >= PATH {
            return 0;
        }
        out[n..n + piece.len()].copy_from_slice(piece);
        n += piece.len();
        wrote_any = true;
    }
    if n == start_n {
        if n + 4 >= PATH {
            return 0;
        }
        out[n..n + 4].copy_from_slice(b"unit");
        n += 4;
    }
    if n + suffix.len() > PATH {
        return 0;
    }
    out[n..n + suffix.len()].copy_from_slice(suffix);
    n += suffix.len();
    let parent = dirname(&out[..n]);
    if !parent.is_empty() && parent != b"." {
        let _ = system.make_directory(parent);
    }
    n
}

pub fn replace_suffix(path: &[u8], suffix: &[u8], out: &mut [u8; PATH]) -> usize {
    let base = basename(path);
    let mut dot = base.len();
    let mut i = base.len();
    while i > 0 {
        i -= 1;
        if base[i] == b'.' {
            dot = i;
            break;
        }
    }
    let n = dot + suffix.len();
    if n > PATH {
        return 0;
    }
    out[..dot].copy_from_slice(&base[..dot]);
    out[dot..n].copy_from_slice(suffix);
    n
}

pub fn translated(o: &Options, line: &Words) -> Result<Translated, &'static [u8]> {
    let mut march = given(line, o.target);
    let mut mabi = given(line, o.abi);
    if let Some(t) = given(line, o.triple) {
        let ct = clang_triple(t)?;
        if march.is_none() {
            march = Some(ct.default_march);
        }
        if mabi.is_none() {
            mabi = ct.default_mabi;
        }
    }
    let mcpu = given(line, o.cpu);
    translate(march, mabi, mcpu)
}

fn target_flags(o: &Options, line: &Words, c: &mut Commands) {
    if let Ok(t) = translated(o, line) {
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
    }
    if let Some(m) = o.model {
        let model = value(line, m);
        c.arg(b"--code-model");
        c.arg(if model == b"medium" { b"medany" } else { model });
    }
    if o.freestanding {
        c.arg(b"--environment");
        c.arg(b"freestanding");
    }
}

#[allow(clippy::too_many_arguments)]
fn converter(
    system: &System,
    o: &Options,
    line: &Words,
    c: &mut Commands,
    pass: &[u8],
    temp: &[u8],
    language: Language,
    version: &[u8],
) {
    c.add(b"cap-lang-cc");
    c.arg(pass);
    push_color(system, o.color, c);
    c.arg(b"--temp-dir");
    c.arg(temp);
    if language == Language::Cxx {
        c.arg(b"--language");
        c.arg(b"c++");
    }
    target_flags(o, line, c);
    c.arg(b"--gcc-version");
    if o.tool.is_clang() {
        c.arg(b"4.2.1");
        c.arg(b"--clang-version");
    }
    c.arg(version);
    if o.ignore_temporal {
        c.arg(b"--ignore-temporal");
    }
    if o.ignore_spatial {
        c.arg(b"--ignore-spatial");
    }
    if o.defer_cross_tu_warnings || o.mode == Mode::Compile || o.mode == Mode::Assembly {
        c.arg(b"--defer-cross-tu-warnings");
    }
    if let Some(t) = given(line, o.triple)
        && let Ok(ct) = clang_triple(t)
        && ct.freebsd_major > 0
    {
        c.arg(b"-U");
        c.arg(b"__linux__");
        c.arg(b"-U");
        c.arg(b"__linux");
        c.arg(b"-U");
        c.arg(b"__gnu_linux__");
        c.arg(b"-U");
        c.arg(b"linux");
        let mut def = [0u8; 32];
        let prefix = b"__FreeBSD__=";
        def[..prefix.len()].copy_from_slice(prefix);
        let n = prefix.len() + decimal(ct.freebsd_major as u64, &mut def[prefix.len()..]);
        c.arg(b"-D");
        c.arg(&def[..n]);
        c.arg(b"-D");
        c.arg(b"__unix__=1");
        c.arg(b"-D");
        c.arg(b"__unix=1");
    }
    let mut k = 0;
    while k < o.cc.count() {
        c.arg(o.cc.get(k));
        k += 1;
    }
}

pub fn run(system: &mut System, tool: Tool, name: &[u8], line: &Words, directory: &[u8]) -> i32 {
    let mut o = Options::new(tool);
    if let Err(r) = o.parse(line) {
        return refuse_as(system, name, scan_color(line), line, &r);
    }
    let mut vb = [0u8; 64];
    let vn = match o.version {
        Some(v) => {
            let w = value(line, v);
            let n = if w.len() > 64 { 64 } else { w.len() };
            vb[..n].copy_from_slice(&w[..n]);
            n
        }
        None => {
            let d = if tool.is_clang() {
                Probes::CLANG
            } else {
                Probes::DEFAULT
            };
            vb[..d.len()].copy_from_slice(d);
            d.len()
        }
    };
    let version = &vb[..vn];
    let probes = Probes::new(version);
    let is_rv32 = match translated(&o, line) {
        Ok(t) => {
            t.target().starts_with(b"rv32")
                || match t.abi {
                    Some(a) => a.starts_with(b"ilp32"),
                    None => false,
                }
        }
        Err(_) => false,
    };
    let machine: &[u8] = if let Some(t) = given(line, o.triple) {
        t
    } else if is_rv32 {
        b"riscv32-unknown-elf"
    } else {
        b"riscv64-unknown-linux-gnu"
    };
    if o.help {
        Probes::help_colored(system, name, o.color);
        return 0;
    }
    if o.probe_version {
        probes.version(system, tool, name);
        return 0;
    }
    if o.probe_dumpversion {
        let _ = system.write(File::OUTPUT, version);
        let _ = system.write(File::OUTPUT, b"\n");
        return 0;
    }
    if o.probe_dumpmachine {
        let _ = system.write(File::OUTPUT, machine);
        let _ = system.write(File::OUTPUT, b"\n");
        return 0;
    }
    if o.probe_as_version {
        Probes::assembler_version(system);
        return 0;
    }
    if let Some(name) = o.probe_file_name {
        let req = value(line, name);
        let mut candidate = [0u8; PATH];
        let cn = concat(&[directory, b"/", req], &mut candidate).unwrap_or(0);
        if cn > 0
            && let Ok(f) = system.open(&candidate[..cn], Access::Read)
        {
            system.close(f);
            let _ = system.write(File::OUTPUT, &candidate[..cn]);
            let _ = system.write(File::OUTPUT, b"\n");
        } else {
            let _ = system.write(File::OUTPUT, req);
            let _ = system.write(File::OUTPUT, b"\n");
        }
        return 0;
    }
    if o.probe_libgcc {
        let _ = system.write(File::OUTPUT, b"libgcc.a\n");
        return 0;
    }
    if o.probe_multi_dir {
        let _ = system.write(File::OUTPUT, b".\n");
        return 0;
    }
    if o.probe_multiarch {
        let _ = system.write(
            File::OUTPUT,
            if is_rv32 {
                b"riscv32-elf\n"
            } else {
                b"riscv64-linux-gnu\n"
            },
        );
        return 0;
    }
    if o.probe_search_dirs {
        let _ = system.write(File::OUTPUT, b"install: ");
        let _ = system.write(File::OUTPUT, directory);
        let _ = system.write(File::OUTPUT, b"/\nprograms: =");
        let _ = system.write(File::OUTPUT, directory);
        let _ = system.write(File::OUTPUT, b"\nlibraries: =");
        let _ = system.write(File::OUTPUT, directory);
        let _ = system.write(File::OUTPUT, b"\n");
        return 0;
    }
    if let Some(prog) = o.probe_prog_name {
        let _ = system.write(File::OUTPUT, value(line, prog));
        let _ = system.write(File::OUTPUT, b"\n");
        return 0;
    }
    if o.input_count == 0 {
        if o.verbose {
            probes.verbose_version(system, tool, name, machine);
            return 0;
        }
        write_fatal_parts(system, name, o.color, &[b"no input files"]);
        return 1;
    }
    let standalone_lisp = o.mode == Mode::Link
        && o.emit_lisp != EmitLisp::None
        && o.emit_lisp_dir.is_none()
        && o.build_manifest.is_none();
    if o.output.is_some() && o.input_count > 1 && (o.mode != Mode::Link || standalone_lisp) {
        write_fatal_parts(
            system,
            name,
            o.color,
            &[b"cannot specify '-o' with '-c', '-S', '-E' or '--emit-lisp' with multiple files"],
        );
        return 1;
    }
    let mut tb = [0u8; PATH];
    let tn = match o.temp_dir {
        Some(t) => {
            let w = value(line, t);
            concat(&[w], &mut tb).unwrap_or(0)
        }
        None => {
            let d = match o.output {
                Some(out) if dirname(value(line, out)) != b"/dev" => dirname(value(line, out)),
                _ => b".",
            };
            concat(&[d], &mut tb).unwrap_or(0)
        }
    };
    let temp = &tb[..tn];
    all(system, &o, name, line, directory, temp, version)
}

fn push_facts_args(c: &mut Commands, facts: Option<&[u8]>, facts_only_deps: bool, unit: u64) {
    if let Some(f) = facts {
        c.arg(if facts_only_deps {
            b"--deps-out"
        } else {
            b"--facts"
        });
        c.arg(f);
        if !facts_only_deps && unit > 0 {
            let mut ub = [0u8; 20];
            let un = decimal(unit, &mut ub);
            c.arg(b"--unit");
            c.arg(&ub[..un]);
        }
    }
}

fn push_cap_lisp_flags(o: &Options, line: &Words, c: &mut Commands) {
    if o.function_sections {
        c.arg(b"--function-sections");
    }
    if o.data_sections {
        c.arg(b"--data-sections");
    }
    if let Some(v) = o.min_function_alignment {
        c.arg(b"--min-function-alignment");
        c.arg(value(line, v));
    }
    if let Some(v) = o.patchable_function_entry {
        c.arg(b"--patchable-function-entry");
        c.arg(value(line, v));
    }
    if o.shadow_call_stack {
        c.arg(b"--shadow-call-stack");
    }
    if o.sanitize_kcfi {
        c.arg(b"--sanitize-kcfi");
    }
    if o.sanitize_cov_trace_pc {
        c.arg(b"--sanitize-coverage-trace-pc");
    }
    if o.no_cap_table_relocs {
        c.arg(b"--no-cap-table-relocs");
    }
    if o.save_restore || (o.opt_oz && !o.no_save_restore) {
        c.arg(b"--save-restore");
    }
}

fn isa_has_compressed(isa: &[u8]) -> bool {
    if isa.is_empty() {
        return true;
    }
    let mut end = isa.len();
    let mut i = 0;
    while i < isa.len() {
        if isa[i] == b'-' {
            end = i;
            break;
        }
        i += 1;
    }
    let core = &isa[..end];
    let mut base_end = core.len();
    i = 0;
    while i < core.len() {
        if core[i] == b'_' {
            base_end = i;
            break;
        }
        i += 1;
    }
    let start = if base_end >= 4
        && (core[0] == b'r' || core[0] == b'R')
        && (core[1] == b'v' || core[1] == b'V')
    {
        4
    } else {
        0
    };
    i = start;
    while i < base_end {
        if core[i] == b'c' || core[i] == b'C' {
            return true;
        }
        i += 1;
    }
    let mut pos = base_end;
    while pos < core.len() {
        if core[pos] == b'_' {
            pos += 1;
            let s = pos;
            while pos < core.len() && core[pos] != b'_' {
                pos += 1;
            }
            let ext = &core[s..pos];
            if ext.len() >= 3
                && (ext[0] == b'z' || ext[0] == b'Z')
                && (ext[1] == b'c' || ext[1] == b'C')
                && (ext[2] == b'a' || ext[2] == b'A' || ext[2] == b'y' || ext[2] == b'Y')
            {
                return true;
            }
        } else {
            pos += 1;
        }
    }
    false
}

fn target_has_compressed(o: &Options, line: &Words) -> bool {
    match translated(o, line) {
        Ok(t) => isa_has_compressed(t.target()),
        Err(_) => false,
    }
}

#[derive(Clone, Copy)]
struct LispOutputs<'a> {
    source: Option<&'a [u8]>,
    opt: Option<&'a [u8]>,
    lowered: Option<&'a [u8]>,
    asm_opt: Option<&'a [u8]>,
}

impl<'a> LispOutputs<'a> {
    fn none() -> LispOutputs<'a> {
        LispOutputs {
            source: None,
            opt: None,
            lowered: None,
            asm_opt: None,
        }
    }

    fn any(&self) -> bool {
        self.source.is_some()
            || self.opt.is_some()
            || self.lowered.is_some()
            || self.asm_opt.is_some()
    }
}

#[allow(clippy::too_many_arguments)]
fn steps_with_lisp(
    system: &System,
    o: &Options,
    line: &Words,
    c: &mut Commands,
    input: &[u8],
    language: Language,
    out: &[u8],
    stem: &[u8],
    temp: &[u8],
    version: &[u8],
    facts: Option<&[u8]>,
    facts_only_deps: bool,
    unit: u64,
    emit_stage: EmitLisp,
    standalone_lisp: bool,
    lisp: LispOutputs,
) -> bool {
    let mut tmp_raw = [0u8; PATH];
    let mut tmp_opt = [0u8; PATH];
    let mut tmp_s_raw = [0u8; PATH];
    let mut tmp_s_opt = [0u8; PATH];
    let mut tmp_s = [0u8; PATH];
    let raw_n = concat(&[stem, b".cap.raw.lisp"], &mut tmp_raw).unwrap_or(0);
    let opt_n = concat(&[stem, b".cap.opt.lisp"], &mut tmp_opt).unwrap_or(0);
    let s_raw_n = concat(&[stem, b".cap.s.raw.lisp"], &mut tmp_s_raw).unwrap_or(0);
    let s_opt_n = concat(&[stem, b".cap.s.opt.lisp"], &mut tmp_s_opt).unwrap_or(0);
    let s_n = concat(&[stem, b".cap.s"], &mut tmp_s).unwrap_or(0);
    match language {
        Language::C | Language::Cxx => {
            if o.mode == Mode::Preprocess {
                converter(system, o, line, c, b"parse", temp, language, version);
                c.arg(b"-E");
                if o.dump_macros {
                    c.arg(b"-dM");
                }
                push_facts_args(c, facts, facts_only_deps, unit);
                if !out.is_empty() {
                    c.arg(b"-o");
                    c.arg(out);
                }
                if input != b"-" {
                    c.arg(input);
                }
                return false;
            }
            if standalone_lisp && emit_stage != EmitLisp::All {
                let run_src_opt = o.optimise && emit_stage != EmitLisp::Source;
                let run_lower = emit_stage == EmitLisp::Lowered || emit_stage == EmitLisp::AsmOpt;
                let run_asm_opt = o.optimise && emit_stage == EmitLisp::AsmOpt;
                let piped = run_src_opt || run_lower || run_asm_opt;
                converter(system, o, line, c, b"import", temp, language, version);
                push_facts_args(c, facts, facts_only_deps, unit);
                if piped {
                    c.arg(b"-o");
                    c.arg(b"-");
                } else if !out.is_empty() {
                    c.arg(b"-o");
                    c.arg(out);
                }
                if input != b"-" {
                    c.arg(input);
                }
                if run_src_opt {
                    c.add(b"cap-opt");
                    push_color(system, o.color, c);
                    c.arg(b"--temp-dir");
                    c.arg(temp);
                    c.arg(b"--spill");
                    c.arg(b"-");
                    target_flags(o, line, c);
                    c.arg(b"-o");
                    if run_lower {
                        c.arg(b"-");
                    } else if !out.is_empty() {
                        c.arg(out);
                    } else {
                        c.arg(b"-");
                    }
                    c.arg(b"-");
                }
                if run_lower {
                    c.add(b"cap-lisp");
                    push_color(system, o.color, c);
                    c.arg(b"--temp-dir");
                    c.arg(temp);
                    target_flags(o, line, c);
                    push_cap_lisp_flags(o, line, c);
                    c.arg(b"-o");
                    if run_asm_opt {
                        c.arg(b"-");
                    } else if !out.is_empty() {
                        c.arg(out);
                    } else {
                        c.arg(b"-");
                    }
                    c.arg(b"-");
                }
                if run_asm_opt {
                    c.add(b"cap-opt");
                    push_color(system, o.color, c);
                    c.arg(b"--temp-dir");
                    c.arg(temp);
                    c.arg(b"--spill");
                    c.arg(b"-");
                    target_flags(o, line, c);
                    if o.opt_size && target_has_compressed(o, line) {
                        c.arg(b"--compress");
                    }
                    c.arg(b"-o");
                    if !out.is_empty() {
                        c.arg(out);
                    } else {
                        c.arg(b"-");
                    }
                    c.arg(b"-");
                }
                return false;
            }
            if lisp.any() || (o.lto && !standalone_lisp && o.mode != Mode::Assembly) {
                let import_out: &[u8] = if o.optimise {
                    match lisp.source {
                        Some(p) => p,
                        None => &tmp_raw[..raw_n],
                    }
                } else {
                    match lisp.source.or(lisp.opt) {
                        Some(p) => p,
                        None => &tmp_raw[..raw_n],
                    }
                };
                converter(system, o, line, c, b"import", temp, language, version);
                push_facts_args(c, facts, facts_only_deps, unit);
                c.arg(b"-o");
                c.arg(import_out);
                if input != b"-" {
                    c.arg(input);
                }
                let cap_lisp_in: &[u8] = if o.optimise {
                    let opt_out: &[u8] = match lisp.opt {
                        Some(p) => p,
                        None => &tmp_opt[..opt_n],
                    };
                    c.add(b"cap-opt");
                    push_color(system, o.color, c);
                    c.arg(b"--temp-dir");
                    c.arg(temp);
                    target_flags(o, line, c);
                    c.arg(b"-o");
                    c.arg(opt_out);
                    c.arg(import_out);
                    opt_out
                } else {
                    import_out
                };
                if standalone_lisp && lisp.lowered.is_none() && lisp.asm_opt.is_none() {
                    return true;
                }
                let low_out: &[u8] = if o.optimise {
                    match lisp.lowered {
                        Some(p) => p,
                        None => &tmp_s_raw[..s_raw_n],
                    }
                } else {
                    match lisp.lowered.or(lisp.asm_opt) {
                        Some(p) => p,
                        None => &tmp_s_raw[..s_raw_n],
                    }
                };
                c.add(b"cap-lisp");
                push_color(system, o.color, c);
                c.arg(b"--temp-dir");
                c.arg(temp);
                target_flags(o, line, c);
                push_cap_lisp_flags(o, line, c);
                c.arg(b"-o");
                c.arg(low_out);
                c.arg(cap_lisp_in);
                let asm_in: &[u8] = if o.optimise {
                    let ao_out: &[u8] = match lisp.asm_opt {
                        Some(p) => p,
                        None => &tmp_s_opt[..s_opt_n],
                    };
                    c.add(b"cap-opt");
                    push_color(system, o.color, c);
                    c.arg(b"--temp-dir");
                    c.arg(temp);
                    target_flags(o, line, c);
                    if o.opt_size && target_has_compressed(o, line) {
                        c.arg(b"--compress");
                    }
                    c.arg(b"-o");
                    c.arg(ao_out);
                    c.arg(low_out);
                    ao_out
                } else {
                    low_out
                };
                if standalone_lisp {
                    return true;
                }
                if o.mode == Mode::Assembly {
                    c.add(b"cap-lang-asm");
                    c.arg(b"export");
                    push_color(system, o.color, c);
                    c.arg(b"--temp-dir");
                    c.arg(temp);
                    c.arg(b"-o");
                    c.arg(out);
                    c.arg(asm_in);
                    return true;
                }
                c.add(b"cap-as");
                push_color(system, o.color, c);
                c.arg(b"--temp-dir");
                c.arg(temp);
                target_flags(o, line, c);
                if o.lto {
                    c.arg(b"--embed-lisp");
                    c.arg(cap_lisp_in);
                }
                c.arg(b"-o");
                c.arg(out);
                c.arg(asm_in);
                return true;
            }
            converter(system, o, line, c, b"import", temp, language, version);
            push_facts_args(c, facts, facts_only_deps, unit);
            c.arg(b"-o");
            c.arg(b"-");
            if input != b"-" {
                c.arg(input);
            }
            if o.optimise {
                c.add(b"cap-opt");
                push_color(system, o.color, c);
                c.arg(b"--temp-dir");
                c.arg(temp);
                c.arg(b"--spill");
                c.arg(b"-");
                target_flags(o, line, c);
                c.arg(b"-o");
                c.arg(b"-");
                c.arg(b"-");
            }
            c.add(b"cap-lisp");
            push_color(system, o.color, c);
            c.arg(b"--temp-dir");
            c.arg(temp);
            target_flags(o, line, c);
            push_cap_lisp_flags(o, line, c);
            c.arg(b"-o");
            c.arg(b"-");
            c.arg(b"-");
            if o.optimise {
                c.add(b"cap-opt");
                push_color(system, o.color, c);
                c.arg(b"--temp-dir");
                c.arg(temp);
                c.arg(b"--spill");
                c.arg(b"-");
                target_flags(o, line, c);
                if o.opt_size && target_has_compressed(o, line) {
                    c.arg(b"--compress");
                }
                c.arg(b"-o");
                c.arg(b"-");
                c.arg(b"-");
            }
            if o.mode == Mode::Assembly {
                c.add(b"cap-lang-asm");
                c.arg(b"export");
                push_color(system, o.color, c);
                c.arg(b"--temp-dir");
                c.arg(temp);
                c.arg(b"-o");
                c.arg(out);
                c.arg(b"-");
                return false;
            }
            c.add(b"cap-as");
            push_color(system, o.color, c);
            c.arg(b"--temp-dir");
            c.arg(temp);
            c.arg(b"--spill");
            c.arg(b"-");
            target_flags(o, line, c);
            c.arg(b"-o");
            c.arg(out);
            c.arg(b"-");
            false
        }
        Language::Assembler | Language::AssemblerCpp => {
            if let Some(low_out) = lisp.lowered
                && !standalone_lisp
            {
                let mut asm_src = input;
                if language == Language::AssemblerCpp {
                    converter(system, o, line, c, b"parse", temp, Language::C, version);
                    c.arg(b"-E");
                    c.arg(b"--assembler");
                    push_facts_args(c, facts, facts_only_deps, unit);
                    if o.mode == Mode::Preprocess || o.mode == Mode::Assembly {
                        if !out.is_empty() {
                            c.arg(b"-o");
                            c.arg(out);
                        }
                        if input != b"-" {
                            c.arg(input);
                        }
                        return true;
                    }
                    c.arg(b"-o");
                    c.arg(&tmp_s[..s_n]);
                    if input != b"-" {
                        c.arg(input);
                    }
                    asm_src = &tmp_s[..s_n];
                }
                if o.mode == Mode::Preprocess || o.mode == Mode::Assembly {
                    return true;
                }
                c.add(b"cap-lang-asm");
                c.arg(b"import");
                push_color(system, o.color, c);
                c.arg(b"--temp-dir");
                c.arg(temp);
                target_flags(o, line, c);
                c.arg(b"-o");
                c.arg(low_out);
                if asm_src != b"-" {
                    c.arg(asm_src);
                }
                c.add(b"cap-as");
                push_color(system, o.color, c);
                c.arg(b"--temp-dir");
                c.arg(temp);
                target_flags(o, line, c);
                c.arg(b"-o");
                c.arg(out);
                c.arg(low_out);
                return true;
            }
            let mut piped_source = false;
            if language == Language::AssemblerCpp {
                converter(system, o, line, c, b"parse", temp, Language::C, version);
                c.arg(b"-E");
                c.arg(b"--assembler");
                push_facts_args(c, facts, facts_only_deps, unit);
                if o.mode == Mode::Preprocess || o.mode == Mode::Assembly {
                    if !out.is_empty() {
                        c.arg(b"-o");
                        c.arg(out);
                    }
                    if input != b"-" {
                        c.arg(input);
                    }
                    return false;
                }
                c.arg(b"-o");
                c.arg(b"-");
                if input != b"-" {
                    c.arg(input);
                }
                piped_source = true;
            }
            if o.mode == Mode::Preprocess || o.mode == Mode::Assembly {
                return false;
            }
            if standalone_lisp {
                c.add(b"cap-lang-asm");
                c.arg(b"import");
                push_color(system, o.color, c);
                c.arg(b"--temp-dir");
                c.arg(temp);
                target_flags(o, line, c);
                if !out.is_empty() {
                    c.arg(b"-o");
                    c.arg(out);
                }
                if piped_source {
                    c.arg(b"-");
                } else if input != b"-" {
                    c.arg(input);
                }
                return false;
            }
            c.add(b"cap-lang-asm");
            c.arg(b"import");
            push_color(system, o.color, c);
            c.arg(b"--temp-dir");
            c.arg(temp);
            target_flags(o, line, c);
            c.arg(b"-o");
            c.arg(b"-");
            if piped_source {
                c.arg(b"-");
            } else if input != b"-" {
                c.arg(input);
            }
            c.add(b"cap-as");
            push_color(system, o.color, c);
            c.arg(b"--temp-dir");
            c.arg(temp);
            c.arg(b"--spill");
            c.arg(b"-");
            target_flags(o, line, c);
            c.arg(b"-o");
            c.arg(out);
            c.arg(b"-");
            false
        }
        Language::Object | Language::WholeArchive | Language::NoWholeArchive => false,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn steps(
    system: &System,
    o: &Options,
    line: &Words,
    c: &mut Commands,
    input: &[u8],
    language: Language,
    out: &[u8],
    stem: &[u8],
    temp: &[u8],
    version: &[u8],
    facts: Option<&[u8]>,
    facts_only_deps: bool,
    unit: u64,
) {
    let _ = steps_with_lisp(
        system,
        o,
        line,
        c,
        input,
        language,
        out,
        stem,
        temp,
        version,
        facts,
        facts_only_deps,
        unit,
        o.emit_lisp,
        false,
        LispOutputs::none(),
    );
}

pub fn all(
    system: &mut System,
    o: &Options,
    name: &[u8],
    line: &Words,
    directory: &[u8],
    temp: &[u8],
    version: &[u8],
) -> i32 {
    let standalone_lisp = o.mode == Mode::Link
        && !o.no_lisp
        && o.emit_lisp != EmitLisp::None
        && o.emit_lisp_dir.is_none()
        && o.build_manifest.is_none();
    let emit_stage = if o.no_lisp || o.mode == Mode::Preprocess {
        EmitLisp::None
    } else if o.emit_lisp != EmitLisp::None {
        o.emit_lisp
    } else {
        EmitLisp::All
    };
    let link_dir: &[u8] = match o.output {
        Some(v) => dirname(value(line, v)),
        None => b".",
    };
    let mut link_lisp_made = Words::new();
    let mut objects = Words::new();
    let mut k = 0;
    while k < o.input_count() {
        let (index, language) = o.input(k);
        k += 1;
        let input = line.get(index);
        if language == Language::Object {
            if o.mode == Mode::Link && !standalone_lisp && !objects.add(input) {
                return 1;
            }
            continue;
        }
        if language == Language::WholeArchive {
            if o.mode == Mode::Link && !standalone_lisp && !objects.add(b"--whole-archive") {
                return 1;
            }
            continue;
        }
        if language == Language::NoWholeArchive {
            if o.mode == Mode::Link && !standalone_lisp && !objects.add(b"--no-whole-archive") {
                return 1;
            }
            continue;
        }
        let mut ob = [0u8; PATH];
        let on = if standalone_lisp {
            match o.output {
                Some(v) => concat(&[value(line, v)], &mut ob).unwrap_or(0),
                None => {
                    let suf: &[u8] = if language == Language::Assembler
                        || language == Language::AssemblerCpp
                    {
                        b".s.lisp"
                    } else {
                        match emit_stage {
                            EmitLisp::Opt => b".opt.lisp",
                            EmitLisp::Lowered => b".s.lisp",
                            EmitLisp::AsmOpt => b".s.opt.lisp",
                            _ => b".lisp",
                        }
                    };
                    replace_suffix(input, suf, &mut ob)
                }
            }
        } else {
            match (o.output, o.mode) {
                (_, Mode::Link) => {
                    let mut b = [0u8; PATH];
                    let n = replace_suffix(input, b".cap.o", &mut b);
                    concat(&[temp, b"/", &b[..n]], &mut ob).unwrap_or(0)
                }
                (Some(v), _) => concat(&[value(line, v)], &mut ob).unwrap_or(0),
                (None, Mode::Preprocess) => 0,
                (None, Mode::Assembly) => replace_suffix(input, b".s", &mut ob),
                (None, Mode::Compile) => replace_suffix(input, b".o", &mut ob),
            }
        };
        let out = &ob[..on];
        let mut lsrc = [0u8; PATH];
        let mut lsrc_n = 0usize;
        let mut lopt = [0u8; PATH];
        let mut lopt_n = 0usize;
        let mut llow = [0u8; PATH];
        let mut llow_n = 0usize;
        let mut lao = [0u8; PATH];
        let mut lao_n = 0usize;
        if emit_stage != EmitLisp::None && o.mode != Mode::Preprocess {
            let mut link_base_buf = [0u8; PATH];
            let sibling_base: &[u8] = if o.mode == Mode::Link && !standalone_lisp {
                if link_dir == b"/dev" || input == b"-" {
                    b"/dev/null"
                } else if link_dir.is_empty() || link_dir == b"." {
                    basename(input)
                } else {
                    let n = concat(&[link_dir, b"/", basename(input)], &mut link_base_buf)
                        .unwrap_or(0);
                    &link_base_buf[..n]
                }
            } else {
                out
            };
            let skip_sibling = !standalone_lisp
                && o.emit_lisp_dir.is_none()
                && (sibling_base.is_empty() || dirname(sibling_base) == b"/dev");
            if !skip_sibling {
                let is_asm =
                    language == Language::Assembler || language == Language::AssemblerCpp;
                if is_asm {
                    if !standalone_lisp {
                        llow_n = match o.emit_lisp_dir {
                            Some(dv) => {
                                let key: &[u8] = if o.mode != Mode::Link
                                    && !out.is_empty()
                                    && dirname(out) != b"/dev"
                                {
                                    out
                                } else {
                                    input
                                };
                                lisp_dir_path(system, value(line, dv), key, b".s.lisp", &mut llow)
                            }
                            None => lisp_sibling_path(sibling_base, b".s.lisp", &mut llow),
                        };
                    }
                } else if standalone_lisp && emit_stage == EmitLisp::All {
                    let base: &[u8] = if o.output.is_some() { out } else { input };
                    lsrc_n = lisp_sibling_path(base, b".lisp", &mut lsrc);
                    if o.optimise {
                        lopt_n = lisp_sibling_path(base, b".opt.lisp", &mut lopt);
                    }
                    llow_n = lisp_sibling_path(base, b".s.lisp", &mut llow);
                    if o.optimise {
                        lao_n = lisp_sibling_path(base, b".s.opt.lisp", &mut lao);
                    }
                } else if !standalone_lisp {
                    let dir_key: &[u8] =
                        if o.mode != Mode::Link && !out.is_empty() && dirname(out) != b"/dev" {
                            out
                        } else {
                            input
                        };
                    let want_source = emit_stage == EmitLisp::Source
                        || emit_stage == EmitLisp::All
                        || (emit_stage == EmitLisp::Default && !o.optimise);
                    let want_opt_as_lisp = emit_stage == EmitLisp::Default && o.optimise;
                    let want_opt = emit_stage == EmitLisp::Opt
                        || (emit_stage == EmitLisp::All && o.optimise);
                    let want_lowered =
                        emit_stage == EmitLisp::Lowered || emit_stage == EmitLisp::All;
                    let want_asm_opt = emit_stage == EmitLisp::AsmOpt
                        || (emit_stage == EmitLisp::All && o.optimise);
                    if want_source {
                        lsrc_n = match o.emit_lisp_dir {
                            Some(dv) => lisp_dir_path(
                                system,
                                value(line, dv),
                                dir_key,
                                b".lisp",
                                &mut lsrc,
                            ),
                            None => lisp_sibling_path(sibling_base, b".lisp", &mut lsrc),
                        };
                    }
                    if want_opt_as_lisp {
                        lopt_n = match o.emit_lisp_dir {
                            Some(dv) => lisp_dir_path(
                                system,
                                value(line, dv),
                                dir_key,
                                b".lisp",
                                &mut lopt,
                            ),
                            None => lisp_sibling_path(sibling_base, b".lisp", &mut lopt),
                        };
                    } else if want_opt {
                        lopt_n = match o.emit_lisp_dir {
                            Some(dv) => lisp_dir_path(
                                system,
                                value(line, dv),
                                dir_key,
                                b".opt.lisp",
                                &mut lopt,
                            ),
                            None => lisp_sibling_path(sibling_base, b".opt.lisp", &mut lopt),
                        };
                    }
                    if want_lowered {
                        llow_n = match o.emit_lisp_dir {
                            Some(dv) => lisp_dir_path(
                                system,
                                value(line, dv),
                                dir_key,
                                b".s.lisp",
                                &mut llow,
                            ),
                            None => lisp_sibling_path(sibling_base, b".s.lisp", &mut llow),
                        };
                    }
                    if want_asm_opt {
                        lao_n = match o.emit_lisp_dir {
                            Some(dv) => lisp_dir_path(
                                system,
                                value(line, dv),
                                dir_key,
                                b".s.opt.lisp",
                                &mut lao,
                            ),
                            None => lisp_sibling_path(sibling_base, b".s.opt.lisp", &mut lao),
                        };
                    }
                }
            }
        }
        let lisp_outs = LispOutputs {
            source: if lsrc_n > 0 { Some(&lsrc[..lsrc_n]) } else { None },
            opt: if lopt_n > 0 { Some(&lopt[..lopt_n]) } else { None },
            lowered: if llow_n > 0 { Some(&llow[..llow_n]) } else { None },
            asm_opt: if lao_n > 0 { Some(&lao[..lao_n]) } else { None },
        };
        if o.mode == Mode::Link && !standalone_lisp && !o.print {
            if let Some(p) = lisp_outs.source && system.size(p).is_err() {
                let _ = link_lisp_made.add(p);
            }
            if let Some(p) = lisp_outs.opt && system.size(p).is_err() {
                let _ = link_lisp_made.add(p);
            }
            if let Some(p) = lisp_outs.lowered && system.size(p).is_err() {
                let _ = link_lisp_made.add(p);
            }
            if let Some(p) = lisp_outs.asm_opt && system.size(p).is_err() {
                let _ = link_lisp_made.add(p);
            }
        }
        let mut sb = [0u8; PATH];
        let base: &[u8] = if on > 0 {
            basename(out)
        } else {
            basename(input)
        };
        let mut own = [0u8; 32];
        let device = on > 0 && dirname(out) == b"/dev" || on == 0 && input == b"-";
        let base: &[u8] = if device {
            let n = process_name(system.process(), &mut own);
            &own[..n]
        } else {
            base
        };
        let sn = concat(&[temp, b"/", base], &mut sb).unwrap_or(0);
        let stem = &sb[..sn];
        let deps = (o.deps_only || o.deps_too)
            && (language == Language::C
                || language == Language::Cxx
                || language == Language::AssemblerCpp);
        let mut c = Commands::new();
        let mut facts = [0u8; PATH];
        let mut fnn = concat(&[stem, b".cap.deps"], &mut facts).unwrap_or(0);
        let mut want_facts = deps;
        let mut user_facts = false;
        let key_src: &[u8] = if !out.is_empty() && dirname(out) != b"/dev" {
            out
        } else if input != b"-" {
            input
        } else {
            base
        };
        if let Some(fv) = o.facts {
            let fp = value(line, fv);
            if fp.len() <= facts.len() {
                facts[..fp.len()].copy_from_slice(fp);
                fnn = fp.len();
                want_facts = true;
                user_facts = true;
            }
        } else if let Some(fdv) = o.facts_dir {
            let dir = value(line, fdv);
            let _ = system.make_directory(dir);
            fnn = facts_dir_path(dir, key_src, &mut facts);
            if fnn > 0 {
                want_facts = true;
                user_facts = true;
            }
        }
        let unit = if user_facts { facts_unit(key_src) } else { 0 };
        let mut parsed = [0u8; PATH];
        let pn = concat(&[stem, b".cap.parse"], &mut parsed).unwrap_or(0);
        if deps && o.deps_only {
            let lang = if language == Language::Cxx {
                Language::Cxx
            } else {
                Language::C
            };
            converter(system, o, line, &mut c, b"parse", temp, lang, version);
            if o.mode == Mode::Preprocess || language == Language::AssemblerCpp {
                c.arg(b"-E");
            }
            if language == Language::AssemblerCpp {
                c.arg(b"--assembler");
            }
            let facts_only_deps = !user_facts;
            c.arg(if facts_only_deps {
                b"--deps-out"
            } else {
                b"--facts"
            });
            c.arg(&facts[..fnn]);
            if !facts_only_deps && unit > 0 {
                let mut ub = [0u8; 20];
                let un = decimal(unit, &mut ub);
                c.arg(b"--unit");
                c.arg(&ub[..un]);
            }
            c.arg(b"-o");
            c.arg(&parsed[..pn]);
            if input != b"-" {
                c.arg(input);
            }
        }
        let mut sequential = false;
        if !o.deps_only {
            let step_facts = if want_facts {
                Some(&facts[..fnn])
            } else {
                None
            };
            sequential = steps_with_lisp(
                system,
                o,
                line,
                &mut c,
                input,
                language,
                out,
                stem,
                temp,
                version,
                step_facts,
                !user_facts,
                unit,
                emit_stage,
                standalone_lisp,
                lisp_outs,
            );
        }
        if c.full() {
            write_error_parts(system, name, o.color, b"", &[b"a command line is too long"]);
            return 1;
        }
        if o.print {
            c.write(system);
        } else {
            let status = if !o.deps_only && !sequential && c.count() > 1 {
                c.run_pipeline(system, directory)
            } else {
                c.run(system, directory)
            };
            if status == 0 && user_facts && fnn > 0 {
                append_compilation_fact(system, o, line, &facts[..fnn], unit);
            }
            if status == 0 && deps {
                let target_default: &[u8] = if o.deps_only && o.output.is_none() {
                    b""
                } else {
                    out
                };
                if !write_deps(system, o, line, input, target_default, &facts[..fnn]) {
                    write_error_parts(
                        system,
                        name,
                        o.color,
                        b"",
                        &[b"cannot write the dependencies"],
                    );
                    remove_intermediates(system, stem);
                    return 1;
                }
            }
            remove_intermediates(system, stem);
            if status != 0 {
                if !out.is_empty() && dirname(out) != b"/dev" && o.mode != Mode::Preprocess {
                    let _ = system.remove(out);
                }
                if let Some(p) = lisp_outs.source {
                    let _ = system.remove(p);
                }
                if let Some(p) = lisp_outs.opt {
                    let _ = system.remove(p);
                }
                if let Some(p) = lisp_outs.lowered {
                    let _ = system.remove(p);
                }
                if let Some(p) = lisp_outs.asm_opt {
                    let _ = system.remove(p);
                }
                return 1;
            }
        }
        if o.mode == Mode::Link && !standalone_lisp && !objects.add(out) {
            return 1;
        }
    }
    if o.mode != Mode::Link || standalone_lisp || o.deps_only {
        return 0;
    }
    let output: &[u8] = match o.output {
        Some(v) => value(line, v),
        None => b"a.out",
    };
    let mut c = Commands::new();
    let mut first = Words::new();
    let mut rest = Words::new();
    let mut made = Words::new();
    if (o.start_files || o.default_libs)
        && let Some(bits) = hosted_bits(system, o, line, temp)
    {
        let mut own = [0u8; 32];
        let base: &[u8] = if dirname(output) == b"/dev" {
            let n = process_name(system.process(), &mut own);
            &own[..n]
        } else {
            basename(output)
        };
        let parts = runtime::parts(bits);
        let mut j = 0;
        while j < parts.len() {
            let wanted = if j == 0 {
                o.start_files
            } else {
                o.default_libs
            };
            if wanted {
                let mut tb = [0u8; PATH];
                let tn = concat(
                    &[temp, b"/", base, b".rt.", parts[j].name, b".lisp"],
                    &mut tb,
                )
                .unwrap_or(0);
                let mut ob = [0u8; PATH];
                let on = concat(&[temp, b"/", base, b".rt.", parts[j].name, b".o"], &mut ob)
                    .unwrap_or(0);
                let kept = made.add(&tb[..tn]) && made.add(&ob[..on]);
                let listed = if j == 0 {
                    first.add(&ob[..on])
                } else {
                    rest.add(&ob[..on])
                };
                if !kept || !listed {
                    return 1;
                }
                if !o.print && !write_file(system, &tb[..tn], parts[j].text) {
                    let _ = system.write(File::ERROR, b"cap-compat: cannot write ");
                    let _ = system.write(File::ERROR, &tb[..tn]);
                    let _ = system.write(File::ERROR, b"\n");
                    remove_all(system, &made);
                    return 1;
                }
                c.add(b"cap-as");
                push_color(system, o.color, &mut c);
                c.arg(b"--temp-dir");
                c.arg(temp);
                target_flags(o, line, &mut c);
                c.arg(b"-o");
                c.arg(&ob[..on]);
                c.arg(&tb[..tn]);
            }
            j += 1;
        }
    }
    c.add(b"cap-compat");
    c.arg(b"ld");
    push_color(system, o.color, &mut c);
    c.arg(b"--temp-dir");
    c.arg(temp);
    c.arg(b"-o");
    c.arg(output);
    if o.no_lisp {
        c.arg(b"--no-lisp");
    }
    if o.lto {
        c.arg(b"--lto");
    }
    if let Some(mv) = o.build_manifest {
        c.arg(b"--emit-build-manifest");
        c.arg(value(line, mv));
    }
    if let Some(dv) = o.emit_lisp_dir {
        c.arg(b"--lisp-dir");
        c.arg(value(line, dv));
    } else if !o.no_lisp && o.temp_dir.is_some() && link_dir != b"/dev" && !link_dir.is_empty() {
        c.arg(b"--lisp-dir");
        c.arg(link_dir);
    }
    let mut i = 0;
    while i < first.count() {
        c.arg(first.get(i));
        i += 1;
    }
    i = 0;
    while i < o.link.count() {
        c.arg(o.link.get(i));
        i += 1;
    }
    i = 0;
    while i < objects.count() {
        c.arg(objects.get(i));
        i += 1;
    }
    i = 0;
    while i < rest.count() {
        c.arg(rest.get(i));
        i += 1;
    }
    if c.full() {
        let _ = system.write(File::ERROR, b"cap-compat: a command line is too long\n");
        remove_all(system, &made);
        return 1;
    }
    if o.print {
        c.write(system);
        return 0;
    }
    let status = c.run(system, directory);
    remove_all(system, &made);
    if status != 0 {
        remove_all(system, &link_lisp_made);
    }
    i = 0;
    while i < objects.count() {
        let w = objects.get(i);
        if w.len() > 6 && &w[w.len() - 6..] == b".cap.o" {
            let mut b = [0u8; PATH];
            let n = concat(&[w], &mut b).unwrap_or(0);
            let _ = system.remove(&b[..n]);
        }
        i += 1;
    }
    if status != 0 { 1 } else { 0 }
}

fn hosted_bits(system: &mut System, o: &Options, line: &Words, temp: &[u8]) -> Option<u32> {
    let t = translated(o, line).ok()?;
    let mut target = Target::new();
    if !t.target().is_empty() {
        target.parse(b"--target", t.target()).ok()?;
    }
    if let Some(a) = t.abi {
        target.parse(b"--abi", a).ok()?;
    }
    if let Some(d) = t.allow_draft {
        target.parse(b"--allow-draft", d).ok()?;
    }
    target.check(system, temp).ok()?;
    if target.capabilities.exist() {
        return None;
    }
    Some(target.base.bits())
}

fn write_file(system: &mut System, path: &[u8], text: &[u8]) -> bool {
    match system.open(path, Access::Write) {
        Ok(f) => {
            let written = system.write(f, text).is_ok();
            system.close(f);
            written
        }
        Err(_) => false,
    }
}

fn remove_all(system: &mut System, files: &Words) {
    let mut i = 0;
    while i < files.count() {
        let _ = system.remove(files.get(i));
        i += 1;
    }
}

fn facts_dir_path(dir: &[u8], key: &[u8], out: &mut [u8; PATH]) -> usize {
    let mut dlen = dir.len();
    while dlen > 1 && dir[dlen - 1] == b'/' {
        dlen -= 1;
    }
    if dlen + 1 >= PATH {
        return 0;
    }
    out[..dlen].copy_from_slice(&dir[..dlen]);
    let mut n = dlen;
    if dlen == 0 || out[n - 1] != b'/' {
        out[n] = b'/';
        n += 1;
    }
    let mut i = 0usize;
    while i < key.len()
        && (key[i] == b'/' || (key[i] == b'.' && i + 1 < key.len() && key[i + 1] == b'/'))
    {
        if key[i] == b'/' {
            i += 1;
        } else {
            i += 2;
        }
    }
    let start = n;
    while i < key.len() {
        if n + 7 >= PATH {
            return 0;
        }
        let b = key[i];
        out[n] = if b == b'/' || b == b'\\' { b'_' } else { b };
        n += 1;
        i += 1;
    }
    if n == start {
        if n + 10 >= PATH {
            return 0;
        }
        out[n..n + 4].copy_from_slice(b"unit");
        n += 4;
    }
    let suf = b".facts";
    if n + suf.len() > PATH {
        return 0;
    }
    out[n..n + suf.len()].copy_from_slice(suf);
    n + suf.len()
}

fn facts_unit(key: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut i = 0;
    while i < key.len() {
        h ^= key[i] as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
        i += 1;
    }
    let id = h & 0x000f_ffff;
    if id == 0 { 1 } else { id }
}

fn push_bytes(buf: &mut [u8], pos: &mut usize, bytes: &[u8]) {
    let avail = buf.len() - *pos;
    let n = if bytes.len() < avail {
        bytes.len()
    } else {
        avail
    };
    buf[*pos..*pos + n].copy_from_slice(&bytes[..n]);
    *pos += n;
}

fn push_lisp_escaped(buf: &mut [u8], pos: &mut usize, bytes: &[u8]) {
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' || b == b'\\' {
            if *pos + 2 > buf.len() {
                break;
            }
            buf[*pos] = b'\\';
            buf[*pos + 1] = b;
            *pos += 2;
        } else if b == b'\n' {
            if *pos + 2 > buf.len() {
                break;
            }
            buf[*pos] = b'\\';
            buf[*pos + 1] = b'n';
            *pos += 2;
        } else if b >= 0x20 && b != 0x7f {
            if *pos + 1 > buf.len() {
                break;
            }
            buf[*pos] = b;
            *pos += 1;
        }
        i += 1;
    }
}

fn append_compilation_fact(
    system: &mut System,
    o: &Options,
    line: &Words,
    facts_path: &[u8],
    unit: u64,
) {
    let file = match system.open(facts_path, Access::Both) {
        Ok(f) => f,
        Err(_) => return,
    };
    if let Ok(end) = system.size(facts_path) {
        let _ = system.seek(file, end);
    }
    let mut buf = [0u8; 4096];
    let mut n = 0usize;
    push_bytes(
        &mut buf,
        &mut n,
        b"(relation compilation [id u64, tool sym, version str, target str, command str] {:key [id]})\n(facts compilation [",
    );
    let mut ub = [0u8; 20];
    let un = decimal(unit, &mut ub);
    push_bytes(&mut buf, &mut n, &ub[..un]);
    push_bytes(&mut buf, &mut n, b" ");
    push_bytes(&mut buf, &mut n, o.tool.name());
    push_bytes(&mut buf, &mut n, b" \"");
    push_bytes(&mut buf, &mut n, cap_common::options::common::VERSION);
    push_bytes(&mut buf, &mut n, b"\" \"");
    if let Ok(t) = translated(o, line)
        && !t.target().is_empty()
    {
        push_lisp_escaped(&mut buf, &mut n, t.target());
    } else {
        push_bytes(&mut buf, &mut n, b"rv64gc");
    }
    push_bytes(&mut buf, &mut n, b"\" \"");
    push_lisp_escaped(&mut buf, &mut n, o.tool.name());
    let mut i = 0;
    while i < line.count() && n + 16 < buf.len() {
        push_bytes(&mut buf, &mut n, b" ");
        push_lisp_escaped(&mut buf, &mut n, line.get(i));
        i += 1;
    }
    push_bytes(&mut buf, &mut n, b"\"])\n");
    let _ = system.write(file, &buf[..n]);
    system.close(file);
}

fn remove_intermediates(system: &mut System, stem: &[u8]) {
    let suffixes: [&[u8]; 10] = [
        b".cap.lisp",
        b".cap.raw.lisp",
        b".cap.opt.lisp",
        b".cap.s.lisp",
        b".cap.s.raw.lisp",
        b".cap.s.opt.lisp",
        b".cap.s",
        b".cap.facts",
        b".cap.deps",
        b".cap.parse",
    ];
    let mut k = 0;
    while k < suffixes.len() {
        let mut b = [0u8; PATH];
        let n = concat(&[stem, suffixes[k]], &mut b).unwrap_or(0);
        if n > 0 {
            let _ = system.remove(&b[..n]);
        }
        k += 1;
    }
}

fn stream_fact_paths(system: &mut System, facts: &[u8], sink: File, phony: bool) -> bool {
    let file = match system.open(facts, Access::Read) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let key = b"(facts file [";
    let mut buf = [0u8; 4096];
    let mut filled = 0usize;
    let mut count = 0usize;
    let mut ok = true;
    loop {
        if filled < buf.len() {
            match system.read(file, &mut buf[filled..]) {
                Ok(0) => {}
                Ok(k) => {
                    filled += k;
                    if filled < buf.len() {}
                }
                Err(_) => {
                    system.close(file);
                    return false;
                }
            }
        }
        if filled == 0 {
            break;
        }
        let mut line_start = 0usize;
        let mut i = 0usize;
        while i < filled {
            if buf[i] == b'\n' {
                let line = &buf[line_start..i];
                let mut extracted: Option<&[u8]> = None;
                if line.len() > key.len() && &line[..key.len()] == key {
                    let mut p = key.len();
                    while p < line.len() && line[p] != b'"' {
                        p += 1;
                    }
                    if p < line.len() {
                        p += 1;
                        let start = p;
                        while p < line.len() && line[p] != b'"' {
                            if line[p] == b'\\' && p + 1 < line.len() {
                                p += 2;
                            } else {
                                p += 1;
                            }
                        }
                        if p < line.len() {
                            extracted = Some(&line[start..p]);
                        }
                    }
                } else if !line.is_empty() && line[0] != b'(' && line[0] != b';' {
                    extracted = Some(line);
                }
                if let Some(path) = extracted
                    && !path.is_empty()
                    && path[0] != b'<'
                {
                    let mut w = [0u8; PATH];
                    let wn = make_word(path, false, &mut w);
                    if !phony {
                        ok = ok
                            && system
                                .write(sink, if count == 0 { b" " } else { b" \\\n  " })
                                .is_ok()
                            && system.write(sink, &w[..wn]).is_ok();
                    } else if count > 0 {
                        ok = ok
                            && system.write(sink, b"\n").is_ok()
                            && system.write(sink, &w[..wn]).is_ok()
                            && system.write(sink, b":\n").is_ok();
                    }
                    count += 1;
                }
                line_start = i + 1;
            }
            i += 1;
        }
        if line_start == 0 {
            if filled < buf.len() {
                break;
            }
            filled = 0;
            continue;
        }
        let rem = filled - line_start;
        if rem > 0 {
            let mut j = 0usize;
            while j < rem {
                buf[j] = buf[line_start + j];
                j += 1;
            }
        }
        filled = rem;
        match system.read(file, &mut buf[filled..]) {
            Ok(0) => break,
            Ok(k) => filled += k,
            Err(_) => {
                system.close(file);
                return false;
            }
        }
    }
    system.close(file);
    ok
}

fn write_deps(
    system: &mut System,
    o: &Options,
    line: &Words,
    input: &[u8],
    out: &[u8],
    facts: &[u8],
) -> bool {
    let mut t = [0u8; PATH];
    let mut tn = 0;
    if !o.targets().is_empty() {
        let mut k = 0;
        while k < o.targets().len() {
            let (v, quoted) = o.targets()[k];
            if k > 0 {
                t[tn] = b' ';
                tn += 1;
            }
            tn += make_word(value(line, v), quoted, &mut t[tn..]);
            k += 1;
        }
    } else if !out.is_empty() {
        tn = make_word(out, false, &mut t);
    } else {
        let mut b = [0u8; PATH];
        let bn = replace_suffix(input, b".o", &mut b);
        tn = make_word(&b[..bn], false, &mut t);
    }
    let mut db = [0u8; PATH];
    let dn = match o.deps_file {
        Some(v) => concat(&[value(line, v)], &mut db).unwrap_or(0),
        None if o.deps_too => {
            let mut dot = out.len();
            let mut j = out.len();
            while j > 0 {
                j -= 1;
                if out[j] == b'.' {
                    dot = j;
                    break;
                }
                if out[j] == b'/' {
                    break;
                }
            }
            concat(&[&out[..dot], b".d"], &mut db).unwrap_or(0)
        }
        None => match o.output {
            Some(v) => concat(&[value(line, v)], &mut db).unwrap_or(0),
            None => 0,
        },
    };
    let sink = if dn == 0 {
        File::OUTPUT
    } else {
        match system.open(&db[..dn], Access::Write) {
            Ok(f) => f,
            Err(_) => return false,
        }
    };
    let mut ok = system.write(sink, &t[..tn]).is_ok() && system.write(sink, b":").is_ok();
    ok = ok && stream_fact_paths(system, facts, sink, false);
    ok = ok && system.write(sink, b"\n").is_ok();
    if ok && o.deps_phony {
        ok = stream_fact_paths(system, facts, sink, true);
    }
    if dn != 0 {
        system.close(sink);
    }
    ok
}

fn make_word(word: &[u8], quoted: bool, out: &mut [u8]) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < word.len() && n + 2 <= out.len() {
        let c = word[i];
        if c == b' ' {
            out[n] = b'\\';
            n += 1;
        } else if c == b'$' && quoted {
            out[n] = b'$';
            n += 1;
        }
        out[n] = c;
        n += 1;
        i += 1;
    }
    n
}

fn process_name(id: u32, out: &mut [u8; 32]) -> usize {
    out[..4].copy_from_slice(b"cap-");
    4 + decimal(id as u64, &mut out[4..])
}

fn parse_u32_decimal(s: &[u8]) -> Option<u32> {
    if s.is_empty() {
        return None;
    }
    let mut v = 0u32;
    let mut i = 0;
    while i < s.len() {
        let b = s[i];
        if !b.is_ascii_digit() {
            return None;
        }
        v = v.checked_mul(10)?.checked_add((b - b'0') as u32)?;
        i += 1;
    }
    Some(v)
}

fn is_pow2_digits(s: &[u8]) -> bool {
    match parse_u32_decimal(s) {
        Some(n) => n > 0 && (n & (n - 1)) == 0,
        None => false,
    }
}

fn is_patchable_spec(s: &[u8]) -> bool {
    let mut comma = s.len();
    let mut i = 0;
    while i < s.len() {
        if s[i] == b',' {
            comma = i;
            break;
        }
        i += 1;
    }
    let n = match parse_u32_decimal(&s[..comma]) {
        Some(v) => v,
        None => return false,
    };
    if comma == s.len() {
        return true;
    }
    match parse_u32_decimal(&s[comma + 1..]) {
        Some(m) => m <= n,
        None => false,
    }
}

impl Options {
    fn apply_sanitize_list(&mut self, list: &[u8], enable: bool) -> bool {
        if list.is_empty() {
            return false;
        }
        let mut start = 0;
        let mut i = 0;
        while i <= list.len() {
            if i == list.len() || list[i] == b',' {
                let item = &list[start..i];
                if item == b"shadow-call-stack" {
                    self.shadow_call_stack = enable;
                } else if item == b"kcfi" {
                    self.sanitize_kcfi = enable;
                } else if item == b"undefined"
                    || item == b"shift"
                    || item == b"shift-base"
                    || item == b"shift-exponent"
                    || item == b"integer-divide-by-zero"
                    || item == b"unreachable"
                    || item == b"bool"
                    || item == b"enum"
                    || item == b"bounds"
                    || item == b"bounds-strict"
                    || item == b"array-bounds"
                    || item == b"local-bounds"
                    || item == b"alignment"
                    || item == b"signed-integer-overflow"
                    || item == b"unsigned-integer-overflow"
                    || item == b"kernel-address"
                    || item == b"kernel-hwaddress"
                {
                } else {
                    return false;
                }
                start = i + 1;
            }
            i += 1;
        }
        true
    }
}
