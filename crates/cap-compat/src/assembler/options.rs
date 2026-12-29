// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::color::Color;
use cap_common::system::system::System;
use cap_common::text::path::{basename, concat, dirname};
use crate::commands::Commands;
use crate::flags::{
    Flag, Flags, Refusal, push_color, refuse, write_error_parts, write_help_colored,
};
use crate::gcc::options::{
    EmitLisp, Value, given, lisp_dir_path, lisp_sibling_path, parse_emit_lisp_stage,
    replace_suffix, value,
};
use crate::gcc::probes::Probes;
use crate::style::Style;
use crate::target::translate;
use crate::tool::Tool;
use crate::words::Words;

const COLOR: u8 = 11;
const EMIT_LISP: u8 = 10;
const EMIT_LISP_DIR: u8 = 13;
const EMIT_LISP_STAGE: u8 = 12;

pub static FLAGS: [Flag; 38] = [
    Flag::new(b"--", Style::Single, NOTHING),
    Flag::new(b"--color", Style::Separate, COLOR),
    Flag::new(b"--color=", Style::Joined, COLOR),
    Flag::new(b"--defsym", Style::Separate, NOTHING),
    Flag::new(b"--defsym=", Style::Joined, NOTHING),
    Flag::new(b"--emit-lisp", Style::Single, EMIT_LISP),
    Flag::new(b"--emit-lisp-dir", Style::Separate, EMIT_LISP_DIR),
    Flag::new(b"--emit-lisp-dir=", Style::Joined, EMIT_LISP_DIR),
    Flag::new(b"--emit-lisp=", Style::Joined, EMIT_LISP_STAGE),
    Flag::new(b"--fatal-warnings", Style::Single, NOTHING),
    Flag::new(b"--gdwarf-2", Style::Single, NOTHING),
    Flag::new(b"--gdwarf-4", Style::Single, NOTHING),
    Flag::new(b"--gdwarf-5", Style::Single, NOTHING),
    Flag::new(b"--help", Style::Single, HELP),
    Flag::new(b"--no-lisp", Style::Single, NO_LISP),
    Flag::new(b"--no-warn", Style::Single, NOTHING),
    Flag::new(b"--print", Style::Single, PRINT),
    Flag::new(b"--temp-dir", Style::Separate, TEMP_DIR),
    Flag::new(b"--version", Style::Single, VERSION),
    Flag::new(b"-EL", Style::Single, NOTHING),
    Flag::new(b"-I", Style::Separate, NOTHING),
    Flag::new(b"-L", Style::Single, NOTHING),
    Flag::new(b"-R", Style::Single, NOTHING),
    Flag::new(b"-V", Style::Single, VERSION),
    Flag::new(b"-W", Style::Single, NOTHING),
    Flag::new(b"-f", Style::Single, NOTHING),
    Flag::new(b"-g", Style::Single, NOTHING),
    Flag::new(b"-h", Style::Single, HELP),
    Flag::new(b"-k", Style::Single, NOTHING),
    Flag::new(b"-mabi=", Style::Joined, MABI),
    Flag::new(b"-march=", Style::Joined, MARCH),
    Flag::new(b"-misa-spec=", Style::Joined, NOTHING),
    Flag::new(b"-mno-arch-attr", Style::Single, NOTHING),
    Flag::new(b"-mno-relax", Style::Single, NOTHING),
    Flag::new(b"-mpriv-spec=", Style::Joined, NOTHING),
    Flag::new(b"-mrelax", Style::Single, RELAX),
    Flag::new(b"-o", Style::Separate, OUTPUT),
    Flag::new(b"-v", Style::Single, VERSION),
];

const HELP: u8 = 9;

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
  --emit-lisp[=STAGE]      Emit canonical CAP assembly LISP (source, opt, lowered, asm-opt, all)
  --emit-lisp-dir DIR      Mirror emitted .s.lisp file under DIR alongside object output
  --no-lisp                Do not keep .s.lisp beside object output
  --print                  Show translated cap-as command without running
  --temp-dir DIR           Directory for scratch files
  --                       Read assembly from stdin
";

const MABI: u8 = 3;
const MARCH: u8 = 2;
const NOTHING: u8 = 5;
const NO_LISP: u8 = 14;
const OUTPUT: u8 = 1;
const PRINT: u8 = 7;
const RELAX: u8 = 4;
const TEMP_DIR: u8 = 8;
const VERSION: u8 = 6;

pub struct Options {
    pub output: Option<Value>,
    pub target: Option<Value>,
    pub abi: Option<Value>,
    pub relax: bool,
    pub help: bool,
    pub version: bool,
    pub print: bool,
    pub emit_lisp: EmitLisp,
    pub emit_lisp_dir: Option<Value>,
    pub no_lisp: bool,
    pub color: Color,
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
            emit_lisp: EmitLisp::None,
            emit_lisp_dir: None,
            no_lisp: false,
            color: Color::Automatic,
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
                TEMP_DIR => self.temp_dir = Some(at),
                _ => {}
            }
        }
        Ok(())
    }
}

pub fn run(system: &mut System, line: &Words, directory: &[u8]) -> i32 {
    let mut o = Options::new();
    if let Err(r) = o.parse(line) {
        return refuse(system, Tool::As, line, &r);
    }
    if o.help {
        write_help_colored(system, o.color, HELP_TEXT);
        return 0;
    }
    if o.version {
        Probes::assembler_version(system);
        return 0;
    }
    let temp_dir = match o.temp_dir {
        Some(t) => value(line, t),
        None => b".",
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
    let mut c = Commands::new();
    let standalone_lisp = !o.no_lisp && o.emit_lisp != EmitLisp::None && o.emit_lisp_dir.is_none();
    if standalone_lisp {
        let mut out_buf = [0u8; 4096];
        let out_path: &[u8] = match o.output {
            Some(v) => value(line, v),
            None => match o.input {
                Some(i) if line.get(i) != b"-" => {
                    let n = replace_suffix(line.get(i), b".s.lisp", &mut out_buf);
                    &out_buf[..n]
                }
                _ => b"a.s.lisp",
            },
        };
        c.add(b"cap-lang-asm");
        c.arg(b"import");
        push_color(system, o.color, &mut c);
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
        c.arg(out_path);
        if let Some(i) = o.input
            && line.get(i) != b"-"
        {
            c.arg(line.get(i));
        }
        if c.full() {
            write_error_parts(
                system,
                b"cap-compat-as",
                o.color,
                b"",
                &[b"the command line is too long"],
            );
            return 1;
        }
        if o.print {
            c.write(system);
            return 0;
        }
        let rc = if c.run(system, directory) != 0 { 1 } else { 0 };
        if rc != 0 && dirname(out_path) != b"/dev" {
            let _ = system.remove(out_path);
        }
        return rc;
    }
    let out_path = match o.output {
        Some(v) => value(line, v),
        None => b"a.out",
    };
    let mut lisp_buf = [0u8; 4096];
    let keep_lisp = !o.no_lisp && (o.emit_lisp_dir.is_some() || dirname(out_path) != b"/dev");
    let lisp_len = if !o.no_lisp && let Some(dv) = o.emit_lisp_dir {
        let key: &[u8] = if dirname(out_path) != b"/dev" {
            out_path
        } else if let Some(i) = o.input
            && line.get(i) != b"-"
        {
            line.get(i)
        } else {
            b"a.s"
        };
        lisp_dir_path(system, value(line, dv), key, b".s.lisp", &mut lisp_buf)
    } else if !o.no_lisp && dirname(out_path) != b"/dev" {
        lisp_sibling_path(out_path, b".s.lisp", &mut lisp_buf)
    } else {
        let base = basename(out_path);
        concat(&[temp_dir, b"/", base, b".cap.s.lisp"], &mut lisp_buf).unwrap_or(0)
    };
    let lisp_path = &lisp_buf[..lisp_len];

    c.add(b"cap-lang-asm");
    c.arg(b"import");
    push_color(system, o.color, &mut c);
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
    push_color(system, o.color, &mut c);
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
        write_error_parts(
            system,
            b"cap-compat-as",
            o.color,
            b"",
            &[b"the command line is too long"],
        );
        return 1;
    }
    if o.print {
        c.write(system);
        return 0;
    }
    let rc = if c.run(system, directory) != 0 { 1 } else { 0 };
    if !keep_lisp || rc != 0 {
        let _ = system.remove(lisp_path);
    }
    if rc != 0 && dirname(out_path) != b"/dev" {
        let _ = system.remove(out_path);
    }
    rc
}
