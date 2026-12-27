// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::color::Color;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;

use crate::commands::Commands;
use crate::flags::{
    Flag, Flags, Refusal, push_color, refuse, write_error_parts, write_help_colored,
};
use crate::gcc::options::{Value, value};
use crate::gcc::probes::BINUTILS;
use crate::ld::script::{Script, Unsupported};
use crate::style::Style;
use crate::tool::Tool;
use crate::words::Words;
use cap_common::text::number::decimal;
use cap_common::text::path::concat;
use cap_common::text::words::one_of;

const OUTPUT: u8 = 1;
const SCRIPT: u8 = 2;
const ENTRY: u8 = 3;
const TEXT: u8 = 4;
const SECTION_START: u8 = 5;
const GC: u8 = 6;
const NO_GC: u8 = 7;
const RELOCATABLE: u8 = 8;
const SHARED: u8 = 9;
const SYMBOLIC: u8 = 10;
const PIE: u8 = 11;
const NO_PIE: u8 = 12;
const Z: u8 = 13;
const DEFSYM: u8 = 14;
const LIBRARY_DIR: u8 = 15;
const LIBRARY: u8 = 16;
const EMULATION: u8 = 17;
const STRIP: u8 = 18;
const BINARY: u8 = 19;
const VERSION: u8 = 20;
const PRINT: u8 = 21;
const TEMP_DIR: u8 = 22;
const NOTHING: u8 = 23;
const BUILD_ID: u8 = 24;
const WHOLE: u8 = 25;
const NO_WHOLE: u8 = 26;
const NO_RELAX: u8 = 27;
const NO_RELAX_GP: u8 = 28;
const COMPARTMENT: u8 = 29;
const MAP: u8 = 30;
const HELP: u8 = 31;
const BUILD_ID_DEFAULT: u8 = 32;
const SONAME_OR_HELP: u8 = 33;
const ICF: u8 = 34;
const COLOR: u8 = 35;
const COLOR_DIAG: u8 = 36;
const EMIT_BUILD_MANIFEST: u8 = 37;
const LISP_DIR: u8 = 38;
const NO_LISP: u8 = 39;
const LTO: u8 = 40;
const EMIT_VERDICT_AXIOMS: u8 = 41;

pub static FLAGS: [Flag; 99] = [
    Flag::new(b"-o", Style::Separate, OUTPUT),
    Flag::new(b"--output=", Style::Joined, OUTPUT),
    Flag::new(b"-T", Style::Separate, SCRIPT),
    Flag::new(b"--script=", Style::Joined, SCRIPT),
    Flag::new(b"-e", Style::Separate, ENTRY),
    Flag::new(b"--entry=", Style::Joined, ENTRY),
    Flag::new(b"-Ttext", Style::Separate, TEXT),
    Flag::new(b"-Ttext=", Style::Joined, TEXT),
    Flag::new(b"--section-start=", Style::Joined, SECTION_START),
    Flag::new(b"--gc-sections", Style::Single, GC),
    Flag::new(b"--no-gc-sections", Style::Single, NO_GC),
    Flag::new(b"-r", Style::Single, RELOCATABLE),
    Flag::new(b"--relocatable", Style::Single, RELOCATABLE),
    Flag::new(b"-shared", Style::Single, SHARED),
    Flag::new(b"--shared", Style::Single, SHARED),
    Flag::new(b"-Bsymbolic", Style::Single, SYMBOLIC),
    Flag::new(b"-pie", Style::Single, PIE),
    Flag::new(b"--pie", Style::Single, PIE),
    Flag::new(b"--no-pie", Style::Single, NO_PIE),
    Flag::new(b"-z", Style::Separate, Z),
    Flag::new(b"--defsym=", Style::Joined, DEFSYM),
    Flag::new(b"--defsym", Style::Separate, DEFSYM),
    Flag::new(b"-L", Style::Separate, LIBRARY_DIR),
    Flag::new(b"-l", Style::Separate, LIBRARY),
    Flag::new(b"-m", Style::Separate, EMULATION),
    Flag::new(b"-s", Style::Single, STRIP),
    Flag::new(b"--strip-all", Style::Single, STRIP),
    Flag::new(b"--oformat=", Style::Joined, BINARY),
    Flag::new(b"--build-id=", Style::Joined, BUILD_ID),
    Flag::new(b"--whole-archive", Style::Single, WHOLE),
    Flag::new(b"--no-whole-archive", Style::Single, NO_WHOLE),
    Flag::new(b"--version", Style::Single, VERSION),
    Flag::new(b"-v", Style::Single, VERSION),
    Flag::new(b"--print", Style::Single, PRINT),
    Flag::new(b"--temp-dir", Style::Separate, TEMP_DIR),
    Flag::new(b"--no-relax", Style::Single, NO_RELAX),
    Flag::new(b"--no-relax-gp", Style::Single, NO_RELAX_GP),
    Flag::new(b"--compartment", Style::Single, COMPARTMENT),
    Flag::new(b"-EL", Style::Single, NOTHING),
    Flag::new(b"-u", Style::Separate, NOTHING),
    Flag::new(b"--undefined=", Style::Joined, NOTHING),
    Flag::new(b"-Map", Style::Separate, MAP),
    Flag::new(b"-Map=", Style::Joined, MAP),
    Flag::new(b"--help", Style::Single, HELP),
    Flag::new(b"-V", Style::Single, VERSION),
    Flag::new(b"--build-id", Style::Single, BUILD_ID_DEFAULT),
    Flag::new(b"--start-group", Style::Single, NOTHING),
    Flag::new(b"--end-group", Style::Single, NOTHING),
    Flag::new(b"-(", Style::Single, NOTHING),
    Flag::new(b"-)", Style::Single, NOTHING),
    Flag::new(b"--as-needed", Style::Single, NOTHING),
    Flag::new(b"--no-as-needed", Style::Single, NOTHING),
    Flag::new(b"-static", Style::Single, NOTHING),
    Flag::new(b"-Bstatic", Style::Single, NOTHING),
    Flag::new(b"-Bdynamic", Style::Single, NOTHING),
    Flag::new(b"-dn", Style::Single, NOTHING),
    Flag::new(b"-dy", Style::Single, NOTHING),
    Flag::new(b"--eh-frame-hdr", Style::Single, NOTHING),
    Flag::new(b"--hash-style=", Style::Joined, NOTHING),
    Flag::new(b"--dynamic-linker=", Style::Joined, NOTHING),
    Flag::new(b"--dynamic-linker", Style::Separate, NOTHING),
    Flag::new(b"-rpath=", Style::Joined, NOTHING),
    Flag::new(b"-rpath", Style::Separate, NOTHING),
    Flag::new(b"-R", Style::Separate, NOTHING),
    Flag::new(b"-soname=", Style::Joined, NOTHING),
    Flag::new(b"-soname", Style::Separate, NOTHING),
    Flag::new(b"-h", Style::Separate, SONAME_OR_HELP),
    Flag::new(b"--export-dynamic", Style::Single, NOTHING),
    Flag::new(b"-E", Style::Single, NOTHING),
    Flag::new(b"--allow-multiple-definition", Style::Single, NOTHING),
    Flag::new(b"--fatal-warnings", Style::Single, NOTHING),
    Flag::new(b"--no-undefined", Style::Single, NOTHING),
    Flag::new(b"-S", Style::Single, NOTHING),
    Flag::new(b"--strip-debug", Style::Single, NOTHING),
    Flag::new(b"-x", Style::Single, NOTHING),
    Flag::new(b"--discard-all", Style::Single, NOTHING),
    Flag::new(b"-X", Style::Single, NOTHING),
    Flag::new(b"--discard-locals", Style::Single, NOTHING),
    Flag::new(b"--color-diagnostics", Style::Single, COLOR_DIAG),
    Flag::new(b"--color=", Style::Joined, COLOR),
    Flag::new(b"--color", Style::Separate, COLOR),
    Flag::new(b"--threads=", Style::Joined, NOTHING),
    Flag::new(b"--print-memory-usage", Style::Single, NOTHING),
    Flag::new(b"--relax", Style::Single, NOTHING),
    Flag::new(b"--oformat", Style::Separate, BINARY),
    Flag::new(b"--emit-relocs", Style::Single, NOTHING),
    Flag::new(b"-q", Style::Single, NOTHING),
    Flag::new(b"--discard-none", Style::Single, NOTHING),
    Flag::new(b"--icf=", Style::Joined, ICF),
    Flag::new(b"--print-gc-sections", Style::Single, NOTHING),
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
    Flag::new(b"--lisp-dir", Style::Separate, LISP_DIR),
    Flag::new(b"--lisp-dir=", Style::Joined, LISP_DIR),
    Flag::new(b"--no-lisp", Style::Single, NO_LISP),
    Flag::new(b"--lto", Style::Single, LTO),
    Flag::new(b"-flto", Style::Single, LTO),
    Flag::new(
        b"--emit-verdict-axioms",
        Style::Separate,
        EMIT_VERDICT_AXIOMS,
    ),
    Flag::new(
        b"--emit-verdict-axioms=",
        Style::Joined,
        EMIT_VERDICT_AXIOMS,
    ),
];

static Z_TRUE: [&[u8]; 11] = [
    b"notext",
    b"norelro",
    b"relro",
    b"now",
    b"noexecstack",
    b"nodefaultlib",
    b"nostart-stop-gc",
    b"pack-relative-relocs",
    b"text",
    b"common-page-size=4096",
    b"common-page-size=0x1000",
];

static EMULATIONS: [&[u8]; 2] = [b"elf64lriscv", b"elf32lriscv"];

pub const LIBRARIES: usize = 32;

pub struct Options {
    pub output: Option<Value>,
    pub script: Option<Value>,
    pub map: Option<Value>,
    pub help: bool,
    pub color: Color,
    pub version: bool,
    pub print: bool,
    pub temp_dir: Option<Value>,
    pub shared: Option<usize>,
    pub symbolic: bool,
    pub compartment: bool,
    pub cap: Words,
    pub inputs: Words,
    pub dirs: [Value; LIBRARIES],
    pub dir_count: usize,
}

impl Options {
    pub fn new() -> Options {
        Options {
            output: None,
            script: None,
            map: None,
            help: false,
            color: Color::Automatic,
            version: false,
            print: false,
            temp_dir: None,
            shared: None,
            symbolic: false,
            compartment: false,
            cap: Words::new(),
            inputs: Words::new(),
            dirs: [(0, 0); LIBRARIES],
            dir_count: 0,
        }
    }

    pub fn parse(&mut self, system: &mut System, line: &Words) -> Result<(), Refusal> {
        let flags = Flags::new(&FLAGS);
        let mut i = 0;
        while i < line.count() {
            let a = line.get(i);
            let here = i;
            i += 1;
            if a.is_empty() || a[0] != b'-' {
                self.inputs.add(a);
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
                    if f.flag.id == SONAME_OR_HELP {
                        self.help = true;
                        continue;
                    }
                    return Err(Refusal {
                        argument: here,
                        reason: b"a value is missing",
                    });
                }
                at = (i, 0);
                i += 1;
            }
            let v = value(line, at);
            let ok = match f.flag.id {
                OUTPUT => {
                    self.output = Some(at);
                    true
                }
                SCRIPT => {
                    if self.script.is_some() {
                        return Err(Refusal {
                            argument: here,
                            reason: b"more than one linker script",
                        });
                    }
                    self.script = Some(at);
                    true
                }
                ENTRY => self.cap.add(b"--entry") && self.cap.add(v),
                TEXT => self.cap.add(b"--text-start") && self.cap.add(v),
                SECTION_START => self.cap.add(b"--section-start") && self.cap.add(v),
                GC => self.cap.add(b"--gc"),
                WHOLE => self.inputs.add(b"--whole-archive"),
                NO_WHOLE => self.inputs.add(b"--no-whole-archive"),
                RELOCATABLE => self.cap.add(b"-r"),
                SHARED => {
                    self.shared = Some(here);
                    true
                }
                SYMBOLIC => {
                    self.symbolic = true;
                    true
                }
                PIE => self.cap.add(b"--pie"),
                NO_GC | NO_PIE | NOTHING => true,
                ICF => {
                    if v == b"safe" || v == b"none" {
                        true
                    } else if v == b"all" {
                        return Err(Refusal {
                            argument: here,
                            reason:
                                b"--icf=all breaks function/sentry pointer identity; use --icf=safe",
                        });
                    } else {
                        return Err(Refusal {
                            argument: here,
                            reason: b"unknown --icf mode (expected safe or none)",
                        });
                    }
                }
                NO_RELAX => self.cap.add(b"--no-relax"),
                NO_RELAX_GP => self.cap.add(b"--no-relax-gp"),
                COMPARTMENT => {
                    self.compartment = true;
                    self.cap.add(b"--compartment")
                }
                Z => {
                    let pre = b"max-page-size=";
                    if v.len() > pre.len() && &v[..pre.len()] == pre {
                        self.cap.add(b"--page-size") && self.cap.add(&v[pre.len()..])
                    } else if !one_of(v, &Z_TRUE) {
                        return Err(Refusal {
                            argument: at.0,
                            reason: b"cap-ld does not do this -z keyword",
                        });
                    } else {
                        true
                    }
                }
                DEFSYM => self.cap.add(b"--define") && self.cap.add(v),
                LIBRARY_DIR => {
                    if self.dir_count == LIBRARIES {
                        return Err(Refusal {
                            argument: here,
                            reason: b"too many -L folders",
                        });
                    }
                    self.dirs[self.dir_count] = at;
                    self.dir_count += 1;
                    true
                }
                LIBRARY => {
                    if !self.library(system, line, v) {
                        return Err(Refusal {
                            argument: here,
                            reason: b"library not found in the -L folders",
                        });
                    }
                    true
                }
                EMULATION => {
                    if !one_of(v, &EMULATIONS) {
                        return Err(Refusal {
                            argument: here,
                            reason: b"cap-ld links RISC-V ELF only",
                        });
                    }
                    true
                }
                STRIP => self.cap.add(b"--no-symbols"),
                BINARY => {
                    if v != b"binary" {
                        return Err(Refusal {
                            argument: here,
                            reason: b"cap-ld writes ELF or binary only",
                        });
                    }
                    self.cap.add(b"--raw")
                }
                BUILD_ID => {
                    if v == b"sha1" {
                        self.cap.add(b"--build-id")
                    } else if v == b"none" {
                        true
                    } else {
                        return Err(Refusal {
                            argument: here,
                            reason: b"cap-ld writes a build ID by sha1 only",
                        });
                    }
                }
                BUILD_ID_DEFAULT => self.cap.add(b"--build-id"),
                HELP => {
                    self.help = true;
                    true
                }
                COLOR => match Color::parse(v) {
                    Some(c) => {
                        self.color = c;
                        true
                    }
                    None => {
                        return Err(Refusal {
                            argument: here,
                            reason: b"--color takes auto, always or never",
                        });
                    }
                },
                COLOR_DIAG => {
                    self.color = Color::Always;
                    true
                }
                EMIT_BUILD_MANIFEST => self.cap.add(b"--emit-build-manifest") && self.cap.add(v),
                LISP_DIR => self.cap.add(b"--lisp-dir") && self.cap.add(v),
                NO_LISP => self.cap.add(b"--no-lisp"),
                LTO => self.cap.add(b"--lto"),
                EMIT_VERDICT_AXIOMS => self.cap.add(b"--emit-verdict-axioms") && self.cap.add(v),
                SONAME_OR_HELP => true,
                VERSION => {
                    self.version = true;
                    true
                }
                PRINT => {
                    self.print = true;
                    true
                }
                TEMP_DIR => {
                    self.temp_dir = Some(at);
                    true
                }
                MAP => {
                    self.map = Some(at);
                    true
                }
                _ => true,
            };
            if !ok {
                return Err(Refusal {
                    argument: here,
                    reason: b"the command line is too long",
                });
            }
        }
        Ok(())
    }

    fn library(&mut self, system: &mut System, line: &Words, name: &[u8]) -> bool {
        let mut path = [0u8; 4096];
        let mut k = 0;
        while k < self.dir_count {
            let dir = value(line, self.dirs[k]);
            k += 1;
            let n = if !name.is_empty() && name[0] == b':' {
                concat(&[dir, b"/", &name[1..]], &mut path).unwrap_or(0)
            } else {
                concat(&[dir, b"/lib", name, b".a"], &mut path).unwrap_or(0)
            };
            if n == 0 {
                continue;
            }
            if let Ok(file) = system.open(&path[..n], Access::Read) {
                system.close(file);
                return self.inputs.add(&path[..n]);
            }
        }
        false
    }
}

pub fn linker_version(system: &mut System) {
    let _ = system.write(File::OUTPUT, b"GNU ld (Cap cap-compat-ld) ");
    let _ = system.write(File::OUTPUT, BINUTILS);
    let _ = system.write(File::OUTPUT, b"\n");
}

fn unsupported(
    system: &mut System,
    color: Color,
    file: &[u8],
    script: &Script,
    u: &Unsupported,
) -> i32 {
    let mut digits = [0u8; 10];
    let n = decimal(u.line as u64, &mut digits);
    if u.end > u.start {
        write_error_parts(
            system,
            b"cap-compat-ld",
            color,
            b"C001",
            &[
                file,
                b":",
                &digits[..n],
                b": unsupported linker script feature: ",
                u.feature,
                b" ('",
                script.slice(u.start, u.end),
                b"')",
            ],
        );
    } else {
        write_error_parts(
            system,
            b"cap-compat-ld",
            color,
            b"C001",
            &[
                file,
                b":",
                &digits[..n],
                b": unsupported linker script feature: ",
                u.feature,
            ],
        );
    }
    1
}

const HELP_TEXT_1: &[u8] = b"\
Usage: cap-compat-ld [options] file...
Cap GNU ld-compatible RISC-V linker driver.
Options:
  --help                   Show this usage summary
  -v, -V, --version        Print version information
  -o FILE, --output=FILE   Output file path (default a.out)
  -T FILE, --script=FILE   Linker script path
  -e SYM, --entry=SYM      Entry point symbol
  -Ttext ADDRESS           Base address for .text
  --section-start=SEC=ADDR Base address for section SEC
  -L DIR                   Add library search directory
  -l LIB                   Link archive libLIB.a
  -m EMULATION             Target emulation (elf64lriscv, elf32lriscv)
  -r, --relocatable        Emit relocatable object output
  -shared, --shared        Emit shared library output
  -Bsymbolic               Bind global definitions locally
  -pie, --pie, --no-pie    Enable or disable position-independent executable
  --gc-sections            Discard unreferenced sections (--no-gc-sections)
";

const HELP_TEXT_2: &[u8] = b"\
  --whole-archive          Link all members of following archives (--no-whole-archive)
  --start-group, --end-group  Rescan archive group until resolved (-(, -))
  --defsym SYM=EXPR        Define symbol SYM to EXPR
  -u SYM, --undefined=SYM  Force undefined reference to SYM
  -s, --strip-all          Omit symbol tables
  -S, --strip-debug        Omit debug sections
  --build-id[=STYLE]       Emit build-id note (sha1, none)
  --oformat FORMAT         Select output format (binary)
  -z KEYWORD               Linker -z option (max-page-size=N, noexecstack, ...)
  --relax, --no-relax      Enable or disable RISC-V relaxation (--no-relax-gp)
  -Map FILE                Write link map to FILE
  -static, -Bstatic        Link statically
  -h NAME, -soname NAME    Set DT_SONAME for shared output
  --compartment            Link a CHERIoT compartment
  --print                  Show translated cap-ld command without running
  --temp-dir DIR           Directory for scratch files
";

pub fn run(system: &mut System, line: &Words, directory: &[u8]) -> i32 {
    let mut o = Options::new();
    if let Err(r) = o.parse(system, line) {
        return refuse(system, Tool::Ld, line, &r);
    }
    if o.help {
        write_help_colored(system, o.color, HELP_TEXT_1);
        let _ = system.write(File::OUTPUT, HELP_TEXT_2);
        return 0;
    }
    if o.version {
        linker_version(system);
        return 0;
    }
    let mut c = Commands::new();
    c.add(b"cap-ld");
    push_color(system, o.color, &mut c);
    c.arg(b"--temp-dir");
    c.arg(match o.temp_dir {
        Some(t) => value(line, t),
        None => b".",
    });
    c.arg(b"-o");
    c.arg(match o.output {
        Some(v) => value(line, v),
        None => b"a.out",
    });
    if o.shared.is_some() {
        c.arg(b"-shared");
        if o.symbolic {
            c.arg(b"-Bsymbolic");
        }
    }
    let mut k = 0;
    while k < o.cap.count() {
        c.arg(o.cap.get(k));
        k += 1;
    }
    let script_file = match o.script {
        Some(s) if o.compartment && value(line, s).ends_with(b"compartment.ldscript") => None,
        other => other,
    };
    if let Some(s) = script_file {
        let file = value(line, s);
        let mut script = Script::new();
        let opened = match system.open(file, Access::Read) {
            Ok(f) => f,
            Err(_) => {
                write_error_parts(
                    system,
                    b"cap-compat-ld",
                    o.color,
                    b"C006",
                    &[b"cannot read the linker script ", file],
                );
                return 1;
            }
        };
        let mut length = 0;
        loop {
            let buffer = script.buffer();
            match system.read(opened, &mut buffer[length..]) {
                Ok(0) => break,
                Ok(n) => length += n,
                Err(_) => break,
            }
            if length == buffer.len() {
                system.close(opened);
                write_error_parts(
                    system,
                    b"cap-compat-ld",
                    o.color,
                    b"",
                    &[b"the linker script is over 1 MiB"],
                );
                return 1;
            }
        }
        system.close(opened);
        script.set_length(length);
        if let Err(u) = script.script(&mut c) {
            return unsupported(system, o.color, file, &script, &u);
        }
        if script.version_local && o.shared.is_some() && !o.symbolic {
            c.arg(b"-Bsymbolic");
        }
    }
    k = 0;
    while k < o.inputs.count() {
        c.arg(o.inputs.get(k));
        k += 1;
    }
    if c.full() {
        let _ = system.write(
            File::ERROR,
            b"cap-compat-ld: error: the command line is too long\n",
        );
        return 1;
    }
    if o.print {
        c.write(system);
        return 0;
    }
    if c.run(system, directory) != 0 {
        return 1;
    }
    if let Some(m) = o.map
        && let Ok(f) = system.open(value(line, m), Access::Write)
    {
        let _ = system.write(f, b"# cap-ld link map\n");
        system.close(f);
    }
    0
}
