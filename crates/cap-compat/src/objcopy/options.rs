// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::color::Color;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_obj::copy_spec::CopySpec;
use cap_obj::object_copier::ObjectCopier;
use crate::flags::{Flag, Flags as Table, Refusal, refuse, write_help_colored};
use crate::gcc::options::{Value, value};
use crate::gcc::probes::BINUTILS;
use crate::style::Style;
use crate::tool::Tool;
use crate::words::Words;

const COLOR: u8 = 15;

pub static FLAGS: [Flag; 51] = [
    Flag::new(b"--add-gnu-debuglink=", Style::Joined, NOTHING),
    Flag::new(b"--color", Style::Separate, COLOR),
    Flag::new(b"--color=", Style::Joined, COLOR),
    Flag::new(b"--gap-fill=", Style::Joined, GAP_FILL),
    Flag::new(b"--help", Style::Single, HELP),
    Flag::new(b"--input-target=", Style::Joined, NOTHING),
    Flag::new(b"--keep-global-symbol", Style::Separate, KEEP_GLOBAL),
    Flag::new(b"--keep-global-symbol=", Style::Joined, KEEP_GLOBAL),
    Flag::new(b"--keep-symbol", Style::Separate, NOTHING),
    Flag::new(b"--keep-symbol=", Style::Joined, NOTHING),
    Flag::new(b"--localize-symbol", Style::Separate, NOTHING),
    Flag::new(b"--localize-symbol=", Style::Joined, NOTHING),
    Flag::new(b"--only-keep-debug", Style::Single, NOTHING),
    Flag::new(b"--only-section=", Style::Joined, ONLY),
    Flag::new(b"--output-target=", Style::Joined, TARGET),
    Flag::new(b"--pad-to=", Style::Joined, PAD_TO),
    Flag::new(
        b"--prefix-alloc-sections",
        Style::Separate,
        PREFIX_ALLOC_SECTIONS,
    ),
    Flag::new(
        b"--prefix-alloc-sections=",
        Style::Joined,
        PREFIX_ALLOC_SECTIONS,
    ),
    Flag::new(b"--prefix-symbols", Style::Separate, PREFIX_SYMBOLS),
    Flag::new(b"--prefix-symbols=", Style::Joined, PREFIX_SYMBOLS),
    Flag::new(b"--preserve-dates", Style::Single, NOTHING),
    Flag::new(b"--remove-section=", Style::Joined, REMOVE),
    Flag::new(b"--set-section-flags", Style::Separate, NOTHING),
    Flag::new(b"--set-section-flags=", Style::Joined, NOTHING),
    Flag::new(b"--strip-all", Style::Single, STRIP_ALL),
    Flag::new(b"--strip-debug", Style::Single, STRIP_DEBUG),
    Flag::new(b"--strip-symbol", Style::Separate, NOTHING),
    Flag::new(b"--strip-symbol=", Style::Joined, NOTHING),
    Flag::new(b"--strip-unneeded", Style::Single, STRIP_DEBUG),
    Flag::new(b"--strip-unneeded-symbol", Style::Separate, NOTHING),
    Flag::new(b"--strip-unneeded-symbol=", Style::Joined, NOTHING),
    Flag::new(b"--verbose", Style::Single, NOTHING),
    Flag::new(b"--version", Style::Single, VERSION),
    Flag::new(b"--wildcard", Style::Single, NOTHING),
    Flag::new(b"-G", Style::Separate, KEEP_GLOBAL),
    Flag::new(b"-I", Style::Separate, NOTHING),
    Flag::new(b"-K", Style::Separate, NOTHING),
    Flag::new(b"-L", Style::Separate, NOTHING),
    Flag::new(b"-N", Style::Separate, NOTHING),
    Flag::new(b"-O", Style::Separate, TARGET),
    Flag::new(b"-R", Style::Separate, REMOVE),
    Flag::new(b"-S", Style::Single, STRIP_ALL),
    Flag::new(b"-V", Style::Single, VERSION),
    Flag::new(b"-g", Style::Single, STRIP_DEBUG),
    Flag::new(b"-h", Style::Single, HELP),
    Flag::new(b"-j", Style::Separate, ONLY),
    Flag::new(b"-o", Style::Separate, OUTPUT_FILE),
    Flag::new(b"-p", Style::Single, NOTHING),
    Flag::new(b"-s", Style::Single, STRIP_ALL),
    Flag::new(b"-v", Style::Single, NOTHING),
    Flag::new(b"-w", Style::Single, NOTHING),
];

const GAP_FILL: u8 = 7;
const HELP: u8 = 6;

const HELP_TEXT: &[u8] = b"\
Usage: cap-compat-objcopy [options] in-file [out-file]
Cap objcopy-compatible raw binary extractor for ELF inputs.
Options:
  -I, --input-target=FORMAT      Input object format name
  -O, --output-target=FORMAT     Output format name (binary only)
  -j, --only-section=NAME        Extract only section NAME
  -R, --remove-section=NAME      Omit section NAME from output
  -S, --strip-all                Accepted compatibility flag
  -g, --strip-debug              Accepted compatibility flag
  --strip-unneeded               Accepted compatibility flag
  --only-keep-debug              Accepted compatibility flag
  --add-gnu-debuglink=FILE       Accepted compatibility flag
  -K, --keep-symbol=NAME         Accepted compatibility flag
  -N, --strip-symbol=NAME        Accepted compatibility flag
  -L, --localize-symbol=NAME     Accepted compatibility flag
  --gap-fill=VAL                 Fill inter-section gaps with byte VAL
  --pad-to=ADDR                  Pad binary output up to address ADDR
  -p, --preserve-dates           Accepted compatibility flag
  -v, --verbose                  Print verbose progress
  -V, --version                  Print version information
  -h, --help                     Show this usage summary
";

const KEEP_GLOBAL: u8 = 11;
const NOTHING: u8 = 4;
const ONLY: u8 = 3;
const OUTPUT_FILE: u8 = 12;
const PAD_TO: u8 = 8;
const PREFIX_ALLOC_SECTIONS: u8 = 14;
const PREFIX_SYMBOLS: u8 = 13;
const REMOVE: u8 = 2;
const STRIP_ALL: u8 = 9;
const STRIP_DEBUG: u8 = 10;
const TARGET: u8 = 1;
const VERSION: u8 = 5;

pub struct Options {
    pub color: Color,
    pub help: bool,
    pub input: Option<usize>,
    pub output: Option<usize>,
    pub output_flag: Option<Value>,
    pub spec: CopySpec,
    pub version: bool,
}

impl Options {
    pub fn new() -> Options {
        Options {
            color: Color::Automatic,
            help: false,
            input: None,
            output: None,
            output_flag: None,
            spec: CopySpec::new(),
            version: false,
        }
    }

    pub fn parse(&mut self, line: &Words) -> Result<(), Refusal> {
        let flags = Table::new(&FLAGS);
        let mut i = 0;
        while i < line.count() {
            let a = line.get(i);
            let here = i;
            i += 1;
            if a.is_empty() || a[0] != b'-' {
                if self.input.is_none() {
                    self.input = Some(here);
                } else if self.output.is_none() {
                    self.output = Some(here);
                } else {
                    return Err(Refusal {
                        argument: here,
                        reason: b"one input and one output only",
                    });
                }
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
                TARGET => {
                    if value(line, at) != b"binary" {
                        return Err(Refusal {
                            argument: at.0,
                            reason: b"cap-compat-objcopy writes -O binary only",
                        });
                    }
                    self.spec.binary = true;
                }
                REMOVE => {
                    if !self.spec.add_remove(value(line, at)) {
                        return Err(Refusal {
                            argument: here,
                            reason: b"too many section names",
                        });
                    }
                }
                ONLY => {
                    if !self.spec.add_only(value(line, at)) {
                        return Err(Refusal {
                            argument: here,
                            reason: b"too many section names",
                        });
                    }
                }
                STRIP_ALL => self.spec.strip_all = true,
                STRIP_DEBUG => self.spec.strip_debug = true,
                KEEP_GLOBAL => {
                    if !self.spec.add_keep_global(value(line, at)) {
                        return Err(Refusal {
                            argument: here,
                            reason: b"too many -G symbol names",
                        });
                    }
                }
                OUTPUT_FILE => self.output_flag = Some(at),
                PREFIX_SYMBOLS => {
                    let _ = self.spec.set_prefix_symbols(value(line, at));
                }
                PREFIX_ALLOC_SECTIONS => {
                    let _ = self.spec.set_prefix_alloc_sections(value(line, at));
                }
                HELP => self.help = true,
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
                GAP_FILL => match ObjectCopier::parse_u64(value(line, at)) {
                    Some(v) => self.spec.gap_fill = (v & 0xff) as u8,
                    None => {
                        return Err(Refusal {
                            argument: here,
                            reason: b"invalid --gap-fill value",
                        });
                    }
                },
                PAD_TO => match ObjectCopier::parse_u64(value(line, at)) {
                    Some(v) => self.spec.pad_to = Some(v),
                    None => {
                        return Err(Refusal {
                            argument: here,
                            reason: b"invalid --pad-to address",
                        });
                    }
                },
                _ => {}
            }
        }
        Ok(())
    }
}

fn copy_back(system: &mut System, from: File, path: &[u8]) -> Result<(), i32> {
    system.seek(from, 0)?;
    let to = system.open(path, Access::Write)?;
    let mut buffer = [0u8; 65536];
    loop {
        let n = system.read(from, &mut buffer)?;
        if n == 0 {
            break;
        }
        system.write(to, &buffer[..n])?;
    }
    system.close(to);
    Ok(())
}

fn fail_msg(system: &mut System, file: &[u8], what: &[u8]) -> i32 {
    let _ = system.write(File::ERROR, b"cap-compat-objcopy: ");
    let _ = system.write(File::ERROR, file);
    let _ = system.write(File::ERROR, b": ");
    let _ = system.write(File::ERROR, what);
    let _ = system.write(File::ERROR, b"\n");
    1
}

pub fn run(system: &mut System, line: &Words) -> i32 {
    run_with_defaults(system, line, false)
}

pub fn run_strip(system: &mut System, line: &Words) -> i32 {
    run_with_defaults(system, line, true)
}

fn run_with_defaults(system: &mut System, line: &Words, strip_default: bool) -> i32 {
    let mut o = Options::new();
    if strip_default {
        o.spec.strip_all = true;
    }
    if let Err(r) = o.parse(line) {
        return refuse(
            system,
            if strip_default {
                Tool::Strip
            } else {
                Tool::Objcopy
            },
            line,
            &r,
        );
    }
    if o.help {
        write_help_colored(system, o.color, HELP_TEXT);
        return 0;
    }
    if o.version {
        if strip_default {
            let _ = system.write(File::OUTPUT, b"GNU strip (Cap cap-compat-strip) ");
        } else {
            let _ = system.write(File::OUTPUT, b"GNU objcopy (Cap cap-compat-objcopy) ");
        }
        let _ = system.write(File::OUTPUT, BINUTILS);
        let _ = system.write(File::OUTPUT, b"\n");
        return 0;
    }
    let input_at = match o.input {
        Some(i) => i,
        None => {
            let _ = system.write(File::ERROR, b"cap-compat-objcopy: error: no input file\n");
            return 1;
        }
    };
    let path = line.get(input_at);
    let file = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => return fail_msg(system, path, b"No such file"),
    };
    let mut input = match Input::new(system, file, None, 16) {
        Ok(i) => i,
        Err(_) => {
            system.close(file);
            return fail_msg(system, path, b"cannot be read");
        }
    };
    let output: &[u8] = match (o.output_flag, o.output) {
        (Some(v), _) => value(line, v),
        (None, Some(i)) => line.get(i),
        (None, None) => path,
    };
    let in_place = output == path;
    let target = if in_place {
        system.open(b".", Access::Temporary)
    } else {
        system.open(output, Access::Write)
    };
    let target = match target {
        Ok(t) => t,
        Err(_) => {
            input.finish();
            system.close(file);
            return fail_msg(system, output, b"cannot be written");
        }
    };
    let result = if o.spec.binary {
        ObjectCopier::copy_to_binary(system, &mut input, &o.spec, target)
    } else {
        ObjectCopier::copy_to_elf(system, &mut input, &o.spec, target)
    };
    input.finish();
    system.close(file);
    if result.is_err() {
        system.close(target);
        return fail_msg(system, output, b"cannot be written");
    }
    if in_place && copy_back(system, target, output).is_err() {
        system.close(target);
        return fail_msg(system, output, b"cannot be written");
    }
    system.close(target);
    0
}
