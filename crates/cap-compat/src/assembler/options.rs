// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::file::File;
use cap_common::system::system::System;

use crate::commands::Commands;
use crate::flags::{Flag, Flags, Refusal, refuse};
use crate::gcc::options::{Value, given, value};
use crate::gcc::probes::Probes;
use crate::style::Style;
use crate::target::translate;
use crate::tool::Tool;
use crate::words::Words;

const OUTPUT: u8 = 1;
const MARCH: u8 = 2;
const MABI: u8 = 3;
const RELAX: u8 = 4;
const NOTHING: u8 = 5;
const VERSION: u8 = 6;
const PRINT: u8 = 7;
const TEMP_DIR: u8 = 8;
const HELP: u8 = 9;
const EMIT_LISP: u8 = 10;

pub static FLAGS: [Flag; 32] = [
    Flag::new(b"-o", Style::Separate, OUTPUT),
    Flag::new(b"-march=", Style::Joined, MARCH),
    Flag::new(b"-mabi=", Style::Joined, MABI),
    Flag::new(b"-mrelax", Style::Single, RELAX),
    Flag::new(b"-mno-relax", Style::Single, NOTHING),
    Flag::new(b"-mno-arch-attr", Style::Single, NOTHING),
    Flag::new(b"--fatal-warnings", Style::Single, NOTHING),
    Flag::new(b"--version", Style::Single, VERSION),
    Flag::new(b"--print", Style::Single, PRINT),
    Flag::new(b"--emit-lisp", Style::Single, EMIT_LISP),
    Flag::new(b"--temp-dir", Style::Separate, TEMP_DIR),
    Flag::new(b"--", Style::Single, NOTHING),
    Flag::new(b"-h", Style::Single, HELP),
    Flag::new(b"--help", Style::Single, HELP),
    Flag::new(b"-V", Style::Single, VERSION),
    Flag::new(b"-v", Style::Single, VERSION),
    Flag::new(b"-I", Style::Separate, NOTHING),
    Flag::new(b"-g", Style::Single, NOTHING),
    Flag::new(b"--gdwarf-2", Style::Single, NOTHING),
    Flag::new(b"--gdwarf-4", Style::Single, NOTHING),
    Flag::new(b"--gdwarf-5", Style::Single, NOTHING),
    Flag::new(b"-W", Style::Single, NOTHING),
    Flag::new(b"--no-warn", Style::Single, NOTHING),
    Flag::new(b"-EL", Style::Single, NOTHING),
    Flag::new(b"-misa-spec=", Style::Joined, NOTHING),
    Flag::new(b"-mpriv-spec=", Style::Joined, NOTHING),
    Flag::new(b"--defsym=", Style::Joined, NOTHING),
    Flag::new(b"--defsym", Style::Separate, NOTHING),
    Flag::new(b"-f", Style::Single, NOTHING),
    Flag::new(b"-k", Style::Single, NOTHING),
    Flag::new(b"-L", Style::Single, NOTHING),
    Flag::new(b"-R", Style::Single, NOTHING),
];

pub struct Options {
    pub output: Option<Value>,
    pub target: Option<Value>,
    pub abi: Option<Value>,
    pub relax: bool,
    pub help: bool,
    pub version: bool,
    pub print: bool,
    pub emit_lisp: bool,
    pub temp_dir: Option<Value>,
    pub input: Option<usize>,
}

impl Options {
    pub fn new() -> Options {
        Options {
            output: None,
            target: None,
            abi: None,
            relax: false,
            help: false,
            version: false,
            print: false,
            emit_lisp: false,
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
            if a.is_empty() || a[0] != b'-' || a == b"-" {
                if self.input.is_some() {
                    return Err(Refusal {
                        argument: here,
                        reason: b"cap-as reads one input file",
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
            match f.flag.id {
                OUTPUT => self.output = Some(at),
                MARCH => self.target = Some(at),
                MABI => self.abi = Some(at),
                RELAX => self.relax = true,
                HELP => self.help = true,
                VERSION => self.version = true,
                PRINT => self.print = true,
                EMIT_LISP => self.emit_lisp = true,
                TEMP_DIR => self.temp_dir = Some(at),
                _ => {}
            }
        }
        Ok(())
    }
}

const HELP_TEXT: &[u8] = b"\
Usage: cap-compat-as [options] [asmfile...]
Cap GNU as-compatible RISC-V assembler driver.
Options:
  -h, --help               Show this usage summary
  -V, -v, --version        Print version information
  -o OBJFILE               Output object path (default a.out)
  -march=ISA               RISC-V ISA string
  -mabi=ABI                RISC-V ABI name
  -mrelax, -mno-relax      Enable or disable relaxation
  -misa-spec=SPEC          RISC-V ISA specification version
  -mpriv-spec=SPEC         RISC-V privileged specification version
  -mno-arch-attr           Accepted compatibility flag
  -I DIR                   Add include directory for .include
  -g, --gdwarf-[2|4|5]     Emit debug metadata
  --defsym SYM=VAL         Define assembler symbol SYM=VAL
  -W, --no-warn            Suppress assembler warnings
  --fatal-warnings         Treat warnings as errors
  -EL                      Little-endian RISC-V output
  -f, -k, -L, -R           Accepted assembler compatibility flags
  --print                  Show translated cap-as command without running
  --temp-dir DIR           Directory for scratch files
  --                       Read assembly from stdin
";

pub fn run(system: &mut System, line: &Words, directory: &[u8]) -> i32 {
    let mut o = Options::new();
    if let Err(r) = o.parse(line) {
        return refuse(system, Tool::As, line, &r);
    }
    if o.help {
        let _ = system.write(File::OUTPUT, HELP_TEXT);
        return 0;
    }
    if o.version {
        Probes::assembler_version(system);
        return 0;
    }
    let mut c = Commands::new();
    if o.emit_lisp {
        c.add(b"cap-lang-asm");
        c.arg(b"import");
        c.arg(b"--temp-dir");
        c.arg(match o.temp_dir {
            Some(t) => value(line, t),
            None => b".",
        });
        c.arg(b"-o");
        c.arg(match o.output {
            Some(v) => value(line, v),
            None => b"a.lisp",
        });
        if let Some(i) = o.input
            && line.get(i) != b"-"
        {
            c.arg(line.get(i));
        }
        if c.full() {
            let _ = system.write(
                File::ERROR,
                b"cap-compat-as: the command line is too long\n",
            );
            return 1;
        }
        if o.print {
            c.write(system);
            return 0;
        }
        return if c.run(system, directory) != 0 { 1 } else { 0 };
    }
    let temp_dir = match o.temp_dir {
        Some(t) => value(line, t),
        None => b".",
    };
    let out_path = match o.output {
        Some(v) => value(line, v),
        None => b"a.out",
    };
    let march = given(line, o.target);
    let mabi = given(line, o.abi);
    let translated = match translate(march, mabi, None) {
        Ok(t) => t,
        Err(reason) => {
            let mut argument = 0;
            if let Some(v) = o.target {
                argument = v.0;
            }
            if let Some(v) = o.abi {
                argument = v.0;
            }
            return refuse(system, Tool::As, line, &Refusal { argument, reason });
        }
    };
    let mut lisp_buf = [0u8; 512];
    let mut ln = 0usize;
    let copy_len = out_path.len().min(500);
    lisp_buf[..copy_len].copy_from_slice(&out_path[..copy_len]);
    ln += copy_len;
    let suf = b".s.lisp";
    lisp_buf[ln..ln + suf.len()].copy_from_slice(suf);
    ln += suf.len();
    let lisp_path = &lisp_buf[..ln];

    c.add(b"cap-lang-asm");
    c.arg(b"import");
    c.arg(b"--temp-dir");
    c.arg(temp_dir);
    if !translated.target().is_empty() {
        c.arg(b"--target");
        c.arg(translated.target());
    }
    if let Some(a) = translated.abi {
        c.arg(b"--abi");
        c.arg(a);
    }
    if let Some(d) = translated.allow_draft {
        c.arg(b"--allow-draft");
        c.arg(d);
    }
    c.arg(b"-o");
    c.arg(lisp_path);
    if let Some(i) = o.input
        && line.get(i) != b"-"
    {
        c.arg(line.get(i));
    }

    c.add(b"cap-as");
    c.arg(b"--temp-dir");
    c.arg(temp_dir);
    if !translated.target().is_empty() {
        c.arg(b"--target");
        c.arg(translated.target());
    }
    if let Some(a) = translated.abi {
        c.arg(b"--abi");
        c.arg(a);
    }
    if let Some(d) = translated.allow_draft {
        c.arg(b"--allow-draft");
        c.arg(d);
    }
    if o.relax {
        c.arg(b"--relax");
    }
    c.arg(b"-o");
    c.arg(out_path);
    c.arg(lisp_path);
    if c.full() {
        let _ = system.write(
            File::ERROR,
            b"cap-compat-as: the command line is too long\n",
        );
        return 1;
    }
    if o.print {
        c.write(system);
        return 0;
    }
    let rc = if c.run(system, directory) != 0 { 1 } else { 0 };
    let _ = system.remove(lisp_path);
    rc
}
