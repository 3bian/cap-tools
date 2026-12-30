// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::color::Color;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common::window::store::Store;
use cap_common_elf::archive::{Archive, MAGIC, THIN};
use cap_common_elf::error::Error;
use cap_common_elf::reader::Reader;
use cap_obj::out_buf::OutBuf;
use cap_obj::symbol_filter::SymbolFilter;
use cap_obj::symbol_record::SIZE as RECORD;
use cap_obj::symbol_table::SymbolTable;
use crate::flags::{Flag, Flags as Table, Refusal, refuse, write_help_colored};
use crate::gcc::options::{Value, value};
use crate::gcc::probes::BINUTILS;
use crate::style::Style;
use crate::tool::Tool;
use crate::words::Words;

const COLOR: u8 = 20;
const DEBUG_SYMS: u8 = 13;
const DEFINED: u8 = 6;
const DYNAMIC: u8 = 15;
const END_OPTIONS: u8 = 19;
const EXTERN: u8 = 4;

pub static FLAGS: [Flag; 39] = [
    Flag::new(b"--", Style::Single, END_OPTIONS),
    Flag::new(b"--color", Style::Separate, COLOR),
    Flag::new(b"--color=", Style::Joined, COLOR),
    Flag::new(b"--debug-syms", Style::Single, DEBUG_SYMS),
    Flag::new(b"--defined-only", Style::Single, DEFINED),
    Flag::new(b"--demangle", Style::Single, NOTHING),
    Flag::new(b"--dynamic", Style::Single, DYNAMIC),
    Flag::new(b"--extern-only", Style::Single, EXTERN),
    Flag::new(b"--format=", Style::Joined, FORMAT),
    Flag::new(b"--help", Style::Single, HELP),
    Flag::new(b"--just-symbol-name", Style::Single, JUST_NAME),
    Flag::new(b"--no-demangle", Style::Single, NOTHING),
    Flag::new(b"--no-sort", Style::Single, UNSORTED),
    Flag::new(b"--numeric-sort", Style::Single, NUMERIC),
    Flag::new(b"--print-file-name", Style::Single, PRINT_FILE_NAME),
    Flag::new(b"--print-size", Style::Single, SIZES),
    Flag::new(b"--reverse-sort", Style::Single, REVERSE),
    Flag::new(b"--size-sort", Style::Single, SIZE_SORT),
    Flag::new(b"--special-syms", Style::Single, SPECIAL_SYMS),
    Flag::new(b"--temp-dir", Style::Separate, TEMP_DIR),
    Flag::new(b"--undefined-only", Style::Single, UNDEFINED),
    Flag::new(b"--version", Style::Single, VERSION),
    Flag::new(b"-A", Style::Single, PRINT_FILE_NAME),
    Flag::new(b"-B", Style::Single, NOTHING),
    Flag::new(b"-C", Style::Single, NOTHING),
    Flag::new(b"-D", Style::Single, DYNAMIC),
    Flag::new(b"-S", Style::Single, SIZES),
    Flag::new(b"-U", Style::Single, DEFINED),
    Flag::new(b"-V", Style::Single, VERSION),
    Flag::new(b"-a", Style::Single, DEBUG_SYMS),
    Flag::new(b"-g", Style::Single, EXTERN),
    Flag::new(b"-h", Style::Single, HELP),
    Flag::new(b"-j", Style::Single, JUST_NAME),
    Flag::new(b"-n", Style::Single, NUMERIC),
    Flag::new(b"-o", Style::Single, PRINT_FILE_NAME),
    Flag::new(b"-p", Style::Single, UNSORTED),
    Flag::new(b"-r", Style::Single, REVERSE),
    Flag::new(b"-u", Style::Single, UNDEFINED),
    Flag::new(b"-v", Style::Single, NUMERIC),
];

const FORMAT: u8 = 11;
const HELP: u8 = 12;

const HELP_TEXT: &[u8] = b"\
Usage: cap-compat-nm [options] [files...]
Cap nm-compatible ELF symbol lister (defaults to a.out).
Options:
  -a, --debug-syms           Include debugger-only symbols
  -A, -o, --print-file-name  Prefix each line with the input filename
  -B                         Use BSD output format
  -C, --demangle             Demangle symbol names (--no-demangle)
  -D, --dynamic              Read dynamic symbols instead of regular symbols
  --format=FORMAT            Select output format (bsd only)
  -g, --extern-only          Show external symbols only
  -j, --just-symbol-name     Print symbol names without addresses or types
  -n, -v, --numeric-sort     Order output by symbol address
  -p, --no-sort              Preserve input symbol order
  -r, --reverse-sort         Invert the sort order
  -S, --print-size           Include symbol sizes
  --size-sort                Order output by symbol size
  --special-syms             Include special symbols
  -u, --undefined-only       Show undefined symbols only
  -U, --defined-only         Show defined symbols only
  -h, --help                 Show this usage summary
  -V, --version              Print version information
  --temp-dir DIR             Directory for scratch files
";

const JUST_NAME: u8 = 18;
const NAME: usize = 4096;
const NOTHING: u8 = 8;
const NUMERIC: u8 = 1;
const PRINT_FILE_NAME: u8 = 14;
const REVERSE: u8 = 7;
const SIZES: u8 = 2;
const SIZE_SORT: u8 = 16;
const SPECIAL_SYMS: u8 = 17;
const TEMP_DIR: u8 = 10;
const UNDEFINED: u8 = 5;
const UNSORTED: u8 = 3;
const VERSION: u8 = 9;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub color: Color,
    pub filter: SymbolFilter,
    pub help: bool,
    pub just_name: bool,
    pub print_file_name: bool,
    pub sizes: bool,
    pub temp_dir: Option<Value>,
    pub version: bool,
}

impl Options {
    pub fn new() -> Options {
        Options {
            color: Color::Automatic,
            filter: SymbolFilter::new(),
            help: false,
            just_name: false,
            print_file_name: false,
            sizes: false,
            temp_dir: None,
            version: false,
        }
    }

    pub fn parse(&mut self, line: &Words, inputs: &mut Words) -> Result<(), Refusal> {
        let flags = Table::new(&FLAGS);
        let mut end_of_options = false;
        let mut i = 0;
        while i < line.count() {
            let a = line.get(i);
            let here = i;
            i += 1;
            if end_of_options || a.is_empty() || a[0] != b'-' {
                inputs.add(a);
                continue;
            }
            if let Some(f) = flags.find(a) {
                if f.flag.id == END_OPTIONS {
                    end_of_options = true;
                    continue;
                }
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
                if f.flag.id == TEMP_DIR {
                    self.temp_dir = Some(at);
                } else if f.flag.id == COLOR {
                    match Color::parse(value(line, at)) {
                        Some(c) => self.color = c,
                        None => {
                            return Err(Refusal {
                                argument: here,
                                reason: b"--color takes auto, always or never",
                            });
                        }
                    }
                } else if f.flag.id == FORMAT {
                    let v = value(line, at);
                    if v != b"bsd" {
                        return Err(Refusal {
                            argument: here,
                            reason: b"cap-compat-nm writes the BSD format only",
                        });
                    }
                } else {
                    self.set(f.flag.id);
                }
                continue;
            }
            let mut k = 1;
            let mut ok = a.len() > 2 && a[1] != b'-';
            while ok && k < a.len() {
                let one = [b'-', a[k]];
                match flags.find(&one) {
                    Some(f) if f.flag.style == Style::Single => self.set(f.flag.id),
                    _ => ok = false,
                }
                k += 1;
            }
            if !ok {
                return Err(Refusal {
                    argument: here,
                    reason: b"",
                });
            }
        }
        Ok(())
    }

    fn set(&mut self, id: u8) {
        match id {
            NUMERIC => self.filter.numeric = true,
            SIZES => self.sizes = true,
            UNSORTED => self.filter.unsorted = true,
            EXTERN => self.filter.extern_only = true,
            UNDEFINED => self.filter.undefined_only = true,
            DEFINED => self.filter.defined_only = true,
            REVERSE => self.filter.reverse = true,
            HELP => self.help = true,
            VERSION => self.version = true,
            DEBUG_SYMS => self.filter.debug_syms = true,
            PRINT_FILE_NAME => self.print_file_name = true,
            DYNAMIC => self.filter.dynamic = true,
            SIZE_SORT => self.filter.size_sort = true,
            SPECIAL_SYMS => self.filter.special_syms = true,
            JUST_NAME => self.just_name = true,
            _ => {}
        }
    }
}

fn fail_msg(system: &mut System, file: &[u8], what: &[u8]) -> i32 {
    let _ = system.write(File::ERROR, b"cap-compat-nm: ");
    let _ = system.write(File::ERROR, file);
    let _ = system.write(File::ERROR, b": ");
    let _ = system.write(File::ERROR, what);
    let _ = system.write(File::ERROR, b"\n");
    1
}

fn list_members(
    system: &mut System,
    input: &mut Input,
    o: &Options,
    table: &mut SymbolTable,
    out: &mut OutBuf,
    store: &mut Store,
    archive_path: &[u8],
) -> Result<(), Error> {
    let archive = Archive::read(system, input)?;
    let mut at = archive.first;
    while let Some(m) = archive.member(system, input, at)? {
        at = m.next;
        if m.special() {
            continue;
        }
        if !o.print_file_name {
            out.put(system, b"\n");
            out.put(system, m.name());
            out.put(system, b":\n");
        }
        if !list_object(
            system,
            input,
            m.data,
            o,
            table,
            out,
            store,
            archive_path,
            m.name(),
        )? {
            out.flush(system);
            let _ = fail_msg(system, m.name(), b"no symbols");
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn list_object(
    system: &mut System,
    input: &mut Input,
    base: u64,
    o: &Options,
    table: &mut SymbolTable,
    out: &mut OutBuf,
    store: &mut Store,
    file_prefix: &[u8],
    member_prefix: &[u8],
) -> Result<bool, Error> {
    let elf = match table.scan(system, input, base, o.filter, store)? {
        Some(e) => e,
        None => return Ok(false),
    };
    let digits = if elf.bits() == 64 { 16 } else { 8 };
    let mut name_buf = [0u8; NAME];
    let mut i = 0;
    while i < store.length() {
        let (rec, n) = table.read_entry(system, input, &elf, store, i, &mut name_buf)?;
        i += 1;
        if o.print_file_name {
            out.put(system, file_prefix);
            out.put(system, b":");
            if !member_prefix.is_empty() {
                out.put(system, member_prefix);
                out.put(system, b":");
            }
        }
        if !o.just_name {
            if rec.undefined {
                let blank = [b' '; 16];
                out.put(system, &blank[..digits as usize]);
            } else {
                out.hex(system, rec.value, digits);
            }
            out.put(system, b" ");
            if o.sizes && rec.size != 0 {
                out.hex(system, rec.size, digits);
                out.put(system, b" ");
            }
            out.put(system, &[rec.letter, b' ']);
        }
        out.put(system, &name_buf[..n]);
        out.put(system, b"\n");
    }
    Ok(true)
}

pub fn run(system: &mut System, line: &Words) -> i32 {
    let mut o = Options::new();
    let mut inputs = Words::new();
    if let Err(r) = o.parse(line, &mut inputs) {
        return refuse(system, Tool::Nm, line, &r);
    }
    if o.help {
        write_help_colored(system, o.color, HELP_TEXT);
        return 0;
    }
    if o.version {
        let _ = system.write(File::OUTPUT, b"GNU nm (Cap cap-compat-nm) ");
        let _ = system.write(File::OUTPUT, BINUTILS);
        let _ = system.write(File::OUTPUT, b"\n");
        return 0;
    }
    if inputs.count() == 0 {
        inputs.add(b"a.out");
    }
    let directory: &[u8] = match o.temp_dir {
        Some(t) => value(line, t),
        None => b".",
    };
    let mut store = match Store::new(system, directory, RECORD, 64) {
        Ok(s) => s,
        Err(_) => return fail_msg(system, directory, b"cannot make a temporary file there"),
    };
    let mut table = SymbolTable::new();
    let mut out = OutBuf::new();
    let mut status = 0;
    let many = inputs.count() > 1;
    let mut k = 0;
    while k < inputs.count() {
        let path = inputs.get(k);
        k += 1;
        let file = match system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => {
                out.flush(system);
                status = fail_msg(system, path, b"No such file");
                continue;
            }
        };
        let mut input = match Input::new(system, file, None, 16) {
            Ok(i) => i,
            Err(_) => {
                system.close(file);
                status = fail_msg(system, path, b"cannot be read");
                continue;
            }
        };
        let mut magic = [0u8; 8];
        let got = Reader::copy(system, &mut input, 0, &mut magic).unwrap_or(0);
        let result = if got == 8 && magic == *THIN {
            Err(Error::Archive)
        } else if got == 8 && magic == *MAGIC {
            list_members(system, &mut input, &o, &mut table, &mut out, &mut store, path)
        } else {
            if many && !o.print_file_name {
                out.put(system, b"\n");
                out.put(system, path);
                out.put(system, b":\n");
            }
            match list_object(
                system,
                &mut input,
                0,
                &o,
                &mut table,
                &mut out,
                &mut store,
                path,
                b"",
            ) {
                Ok(true) => Ok(()),
                Ok(false) => {
                    out.flush(system);
                    let _ = fail_msg(system, path, b"no symbols");
                    Ok(())
                }
                Err(e) => Err(e),
            }
        };
        input.finish();
        system.close(file);
        if let Err(e) = result {
            out.flush(system);
            status = fail_msg(
                system,
                path,
                if e == Error::Archive && got == 8 && magic == *THIN {
                    b"unsupported: a thin archive (list its members' files instead)"
                } else {
                    b"file format not recognized"
                },
            );
        }
    }
    out.flush(system);
    store.finish(system);
    status
}
