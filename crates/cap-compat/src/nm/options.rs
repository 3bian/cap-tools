// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::color::Color;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common::window::store::Store;
use cap_common_elf::archive::Archive;
use cap_common_elf::binding::Binding;
use cap_common_elf::error::Error;
use cap_common_elf::flags::Flags;
use cap_common_elf::reader::Reader;
use cap_common_elf::section::Section;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::symbol::Symbol;

use crate::flags::{Flag, Flags as Table, Refusal, refuse, write_help_colored};
use crate::gcc::options::{Value, value};
use crate::gcc::probes::BINUTILS;
use crate::style::Style;
use crate::tool::Tool;
use crate::words::Words;
use cap_common::text::field::Field;

const NUMERIC: u8 = 1;
const SIZES: u8 = 2;
const UNSORTED: u8 = 3;
const EXTERN: u8 = 4;
const UNDEFINED: u8 = 5;
const DEFINED: u8 = 6;
const REVERSE: u8 = 7;
const NOTHING: u8 = 8;
const VERSION: u8 = 9;
const TEMP_DIR: u8 = 10;
const FORMAT: u8 = 11;
const HELP: u8 = 12;
const DEBUG_SYMS: u8 = 13;
const PRINT_FILE_NAME: u8 = 14;
const DYNAMIC: u8 = 15;
const SIZE_SORT: u8 = 16;
const SPECIAL_SYMS: u8 = 17;
const JUST_NAME: u8 = 18;
const END_OPTIONS: u8 = 19;
const COLOR: u8 = 20;

pub static FLAGS: [Flag; 39] = [
    Flag::new(b"-n", Style::Single, NUMERIC),
    Flag::new(b"-v", Style::Single, NUMERIC),
    Flag::new(b"--numeric-sort", Style::Single, NUMERIC),
    Flag::new(b"-S", Style::Single, SIZES),
    Flag::new(b"--print-size", Style::Single, SIZES),
    Flag::new(b"-p", Style::Single, UNSORTED),
    Flag::new(b"--no-sort", Style::Single, UNSORTED),
    Flag::new(b"-g", Style::Single, EXTERN),
    Flag::new(b"--extern-only", Style::Single, EXTERN),
    Flag::new(b"-u", Style::Single, UNDEFINED),
    Flag::new(b"--undefined-only", Style::Single, UNDEFINED),
    Flag::new(b"--defined-only", Style::Single, DEFINED),
    Flag::new(b"-r", Style::Single, REVERSE),
    Flag::new(b"-B", Style::Single, NOTHING),
    Flag::new(b"--format=", Style::Joined, FORMAT),
    Flag::new(b"--version", Style::Single, VERSION),
    Flag::new(b"--temp-dir", Style::Separate, TEMP_DIR),
    Flag::new(b"-h", Style::Single, HELP),
    Flag::new(b"--help", Style::Single, HELP),
    Flag::new(b"--color=", Style::Joined, COLOR),
    Flag::new(b"--color", Style::Separate, COLOR),
    Flag::new(b"-V", Style::Single, VERSION),
    Flag::new(b"-a", Style::Single, DEBUG_SYMS),
    Flag::new(b"--debug-syms", Style::Single, DEBUG_SYMS),
    Flag::new(b"-A", Style::Single, PRINT_FILE_NAME),
    Flag::new(b"-o", Style::Single, PRINT_FILE_NAME),
    Flag::new(b"--print-file-name", Style::Single, PRINT_FILE_NAME),
    Flag::new(b"-C", Style::Single, NOTHING),
    Flag::new(b"--demangle", Style::Single, NOTHING),
    Flag::new(b"--no-demangle", Style::Single, NOTHING),
    Flag::new(b"-D", Style::Single, DYNAMIC),
    Flag::new(b"--dynamic", Style::Single, DYNAMIC),
    Flag::new(b"-U", Style::Single, DEFINED),
    Flag::new(b"--reverse-sort", Style::Single, REVERSE),
    Flag::new(b"--size-sort", Style::Single, SIZE_SORT),
    Flag::new(b"--special-syms", Style::Single, SPECIAL_SYMS),
    Flag::new(b"-j", Style::Single, JUST_NAME),
    Flag::new(b"--just-symbol-name", Style::Single, JUST_NAME),
    Flag::new(b"--", Style::Single, END_OPTIONS),
];

pub const RECORD: usize = 56;
const PREFIX: usize = 24;
const NAME: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub numeric: bool,
    pub sizes: bool,
    pub unsorted: bool,
    pub extern_only: bool,
    pub undefined_only: bool,
    pub defined_only: bool,
    pub reverse: bool,
    pub help: bool,
    pub color: Color,
    pub version: bool,
    pub debug_syms: bool,
    pub print_file_name: bool,
    pub dynamic: bool,
    pub size_sort: bool,
    pub special_syms: bool,
    pub just_name: bool,
    pub temp_dir: Option<Value>,
}

impl Options {
    pub fn new() -> Options {
        Options {
            numeric: false,
            sizes: false,
            unsorted: false,
            extern_only: false,
            undefined_only: false,
            defined_only: false,
            reverse: false,
            help: false,
            color: Color::Automatic,
            version: false,
            debug_syms: false,
            print_file_name: false,
            dynamic: false,
            size_sort: false,
            special_syms: false,
            just_name: false,
            temp_dir: None,
        }
    }

    fn set(&mut self, id: u8) {
        match id {
            NUMERIC => self.numeric = true,
            SIZES => self.sizes = true,
            UNSORTED => self.unsorted = true,
            EXTERN => self.extern_only = true,
            UNDEFINED => self.undefined_only = true,
            DEFINED => self.defined_only = true,
            REVERSE => self.reverse = true,
            HELP => self.help = true,
            VERSION => self.version = true,
            DEBUG_SYMS => self.debug_syms = true,
            PRINT_FILE_NAME => self.print_file_name = true,
            DYNAMIC => self.dynamic = true,
            SIZE_SORT => self.size_sort = true,
            SPECIAL_SYMS => self.special_syms = true,
            JUST_NAME => self.just_name = true,
            _ => {}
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
}

pub struct Out {
    bytes: [u8; 65536],
    length: usize,
}

impl Out {
    pub fn new() -> Out {
        Out {
            bytes: [0; 65536],
            length: 0,
        }
    }

    pub fn put(&mut self, system: &mut System, b: &[u8]) {
        if self.length + b.len() > self.bytes.len() {
            self.flush(system);
        }
        if b.len() > self.bytes.len() {
            let _ = system.write(File::OUTPUT, b);
            return;
        }
        self.bytes[self.length..self.length + b.len()].copy_from_slice(b);
        self.length += b.len();
    }

    pub fn flush(&mut self, system: &mut System) {
        let _ = system.write(File::OUTPUT, &self.bytes[..self.length]);
        self.length = 0;
    }

    pub fn hex(&mut self, system: &mut System, value: u64, digits: u32) {
        let mut text = [0u8; 16];
        let mut k = 0;
        while k < digits {
            let shift = (digits - 1 - k) * 4;
            let d = ((value >> shift) & 15) as u8;
            text[k as usize] = if d < 10 { b'0' + d } else { b'a' + d - 10 };
            k += 1;
        }
        self.put(system, &text[..digits as usize]);
    }
}

pub struct Elf {
    pub reader: Reader,
    pub symbols: Section,
    pub strings: Section,
    pub names: Section,
    pub bits: u32,
}

impl Elf {
    pub fn open(system: &mut System, input: &mut Input, base: u64) -> Result<Option<Elf>, Error> {
        Elf::open_kind(system, input, base, false)
    }

    pub fn open_kind(
        system: &mut System,
        input: &mut Input,
        base: u64,
        dynamic: bool,
    ) -> Result<Option<Elf>, Error> {
        let want = if dynamic {
            SectionType::Dynsym
        } else {
            SectionType::Symtab
        };
        let reader = Reader::new(system, input, base)?;
        let header = reader.header();
        let mut k = 1;
        while k < header.section_count {
            let s = reader.section(system, input, k)?;
            if s.kind == want {
                let strings = reader.section(system, input, s.link)?;
                let names = reader.section(system, input, header.names)?;
                return Ok(Some(Elf {
                    reader,
                    symbols: s,
                    strings,
                    names,
                    bits: header.bits,
                }));
            }
            k += 1;
        }
        Ok(None)
    }

    pub fn count(&self) -> u64 {
        let size = Symbol::size(self.bits) as u64;
        self.symbols.size / size
    }

    pub fn symbol(
        &self,
        system: &mut System,
        input: &mut Input,
        index: u64,
    ) -> Result<Symbol, Error> {
        let mut one = [Symbol::new(0, Binding::Local, 0, 0, 0)];
        let n = self
            .reader
            .symbols(system, input, &self.symbols, index, &mut one)?;
        if n == 0 {
            return Err(Error::Format);
        }
        Ok(one[0])
    }

    pub fn name(
        &self,
        system: &mut System,
        input: &mut Input,
        offset: u32,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        self.reader.name(system, input, &self.strings, offset, out)
    }

    pub fn letter(&self, system: &mut System, input: &mut Input, s: &Symbol) -> Result<u8, Error> {
        if s.kind == Symbol::SECTION || s.kind == Symbol::FILE {
            return Ok(0);
        }
        let weak = s.binding == Binding::Weak;
        let object = s.kind == Symbol::OBJECT;
        if s.section == Symbol::COMMON {
            return Ok(b'C');
        }
        if s.section == Symbol::UNDEFINED {
            return Ok(if weak {
                if object { b'v' } else { b'w' }
            } else {
                b'U'
            });
        }
        if s.kind == 10 {
            return Ok(b'i');
        }
        if weak {
            return Ok(if object { b'V' } else { b'W' });
        }
        if s.binding == Binding::Other(10) {
            return Ok(b'u');
        }
        let global = s.binding == Binding::Global;
        let c = if s.section == Symbol::ABSOLUTE {
            b'a'
        } else if s.section >= 0xff00 {
            b'?'
        } else {
            let section = self.reader.section(system, input, s.section)?;
            let mut name = [0u8; 256];
            let n = match self
                .reader
                .name(system, input, &self.names, section.name, &mut name)
            {
                Ok(n) => n,
                Err(Error::Limit) => 256,
                Err(e) => return Err(e),
            };
            section_letter(&name[..n], &section)
        };
        Ok(if global && c != b'?' {
            c.to_ascii_uppercase()
        } else {
            c
        })
    }
}

fn section_letter(name: &[u8], s: &Section) -> u8 {
    let alloc = s.flags.has(Flags::ALLOC);
    let contents = s.kind != SectionType::Nobits;
    if s.flags.has(Flags::EXECUTE) {
        return b't';
    }
    if alloc && contents {
        return if s.flags.has(Flags::WRITE) {
            b'd'
        } else {
            b'r'
        };
    }
    if !contents {
        return b'b';
    }
    let debug = name.starts_with(b".debug")
        || name.starts_with(b".zdebug")
        || name.starts_with(b".stab")
        || name.starts_with(b".line")
        || name.starts_with(b".gnu.linkonce.wi.");
    if debug {
        return b'N';
    }
    if !s.flags.has(Flags::WRITE) {
        return b'n';
    }
    b'?'
}

pub struct Lister {
    pub options: Options,
    pub out: Out,
    first: [u8; NAME],
    second: [u8; NAME],
}

impl Lister {
    pub fn new(options: Options) -> Lister {
        Lister {
            options,
            out: Out::new(),
            first: [0; NAME],
            second: [0; NAME],
        }
    }

    fn record(
        &mut self,
        system: &mut System,
        input: &mut Input,
        elf: &Elf,
        index: u64,
        out: &mut [u8; RECORD],
    ) -> Result<bool, Error> {
        let s = elf.symbol(system, input, index)?;
        let letter = elf.letter(system, input, &s)?;
        if letter == 0 || s.name == 0 && s.section == Symbol::UNDEFINED {
            return Ok(false);
        }
        let undefined = letter == b'U' || letter == b'w' || letter == b'v';
        let global = letter.is_ascii_uppercase()
            || letter == b'w'
            || letter == b'v'
            || letter == b'i'
            || letter == b'u';
        let o = self.options;
        if o.undefined_only && !undefined || o.defined_only && undefined || o.extern_only && !global
        {
            return Ok(false);
        }
        let n = match elf.name(system, input, s.name, &mut self.first) {
            Ok(n) => n,
            Err(Error::Limit) => NAME,
            Err(e) => return Err(e),
        };
        let name = &self.first[..n];
        if !o.special_syms
            && s.binding == Binding::Local
            && (name.starts_with(b"$x") || name.starts_with(b"$d") || name.starts_with(b".L"))
        {
            return Ok(false);
        }
        let mut r = [0u8; RECORD];
        Field::set(&mut r, 0, 8, s.value);
        Field::set(&mut r, 8, 8, s.size);
        Field::set(&mut r, 16, 4, s.name as u64);
        Field::set(&mut r, 20, 4, n as u64);
        Field::set(&mut r, 24, 4, index);
        r[28] = letter;
        r[29] = undefined as u8;
        let p = if n < PREFIX { n } else { PREFIX };
        r[RECORD - PREFIX..RECORD - PREFIX + p].copy_from_slice(&self.first[..p]);
        *out = r;
        Ok(true)
    }

    fn before(
        &mut self,
        system: &mut System,
        input: &mut Input,
        elf: &Elf,
        a: &[u8; RECORD],
        b: &[u8; RECORD],
    ) -> Result<bool, Error> {
        let o = self.options;
        let mut order = 0i32;
        if o.size_sort {
            let (sa, sb) = (Field::get(a, 8, 8), Field::get(b, 8, 8));
            if sa != sb {
                order = if sa < sb { -1 } else { 1 };
            }
        } else if o.numeric {
            let (ua, ub) = (a[29] != 0, b[29] != 0);
            if ua != ub {
                order = if ua { -1 } else { 1 };
            } else if !ua && Field::get(a, 0, 8) != Field::get(b, 0, 8) {
                order = if Field::get(a, 0, 8) < Field::get(b, 0, 8) {
                    -1
                } else {
                    1
                };
            }
        }
        if order == 0 {
            order = self.names(system, input, elf, a, b)?;
        }
        if order == 0 {
            let (ia, ib) = (Field::get(a, 24, 4) as u32, Field::get(b, 24, 4) as u32);
            return Ok(ia < ib);
        }
        Ok(if o.reverse { order > 0 } else { order < 0 })
    }

    fn names(
        &mut self,
        system: &mut System,
        input: &mut Input,
        elf: &Elf,
        a: &[u8; RECORD],
        b: &[u8; RECORD],
    ) -> Result<i32, Error> {
        let (na, nb) = (Field::get(a, 20, 4) as usize, Field::get(b, 20, 4) as usize);
        let pa = if na < PREFIX { na } else { PREFIX };
        let pb = if nb < PREFIX { nb } else { PREFIX };
        let c = compare(
            &a[RECORD - PREFIX..RECORD - PREFIX + pa],
            &b[RECORD - PREFIX..RECORD - PREFIX + pb],
        );
        if c != 0 || na <= PREFIX && nb <= PREFIX {
            return Ok(c);
        }
        let la = match elf.name(system, input, Field::get(a, 16, 4) as u32, &mut self.first) {
            Ok(n) => n,
            Err(Error::Limit) => NAME,
            Err(e) => return Err(e),
        };
        let lb = match elf.name(system, input, Field::get(b, 16, 4) as u32, &mut self.second) {
            Ok(n) => n,
            Err(Error::Limit) => NAME,
            Err(e) => return Err(e),
        };
        Ok(compare(&self.first[..la], &self.second[..lb]))
    }

    pub fn list(
        &mut self,
        system: &mut System,
        input: &mut Input,
        base: u64,
        store: &mut Store,
        file_prefix: &[u8],
        member_prefix: &[u8],
    ) -> Result<bool, Error> {
        let elf = match Elf::open_kind(system, input, base, self.options.dynamic)? {
            Some(e) => e,
            None => return Ok(false),
        };
        store.truncate(0);
        let count = elf.count();
        let mut r = [0u8; RECORD];
        let mut k = 1;
        while k < count {
            if self.record(system, input, &elf, k, &mut r)? {
                store.add(system, &r).map_err(Error::Window)?;
            }
            k += 1;
        }
        if !self.options.unsorted {
            self.sort(system, input, &elf, store)?;
        } else if self.options.reverse {
            let n = store.length();
            let mut i = 0;
            while i < n / 2 {
                swap(system, store, i, n - 1 - i)?;
                i += 1;
            }
        }
        let digits = if elf.bits == 64 { 16 } else { 8 };
        let mut i = 0;
        while i < store.length() {
            store.get(system, i, &mut r).map_err(Error::Window)?;
            i += 1;
            if self.options.print_file_name {
                self.out.put(system, file_prefix);
                self.out.put(system, b":");
                if !member_prefix.is_empty() {
                    self.out.put(system, member_prefix);
                    self.out.put(system, b":");
                }
            }
            if !self.options.just_name {
                if r[29] != 0 {
                    let blank = [b' '; 16];
                    self.out.put(system, &blank[..digits as usize]);
                } else {
                    self.out.hex(system, Field::get(&r, 0, 8), digits);
                }
                self.out.put(system, b" ");
                let size = Field::get(&r, 8, 8);
                if self.options.sizes && size != 0 {
                    self.out.hex(system, size, digits);
                    self.out.put(system, b" ");
                }
                self.out.put(system, &[r[28], b' ']);
            }
            let n = match elf.name(system, input, Field::get(&r, 16, 4) as u32, &mut self.first) {
                Ok(n) => n,
                Err(Error::Limit) => NAME,
                Err(e) => return Err(e),
            };
            self.out.put(system, &self.first[..n]);
            self.out.put(system, b"\n");
        }
        Ok(true)
    }

    fn sort(
        &mut self,
        system: &mut System,
        input: &mut Input,
        elf: &Elf,
        store: &mut Store,
    ) -> Result<(), Error> {
        let n = store.length();
        if n < 2 {
            return Ok(());
        }
        let mut start = n / 2;
        while start > 0 {
            start -= 1;
            self.sift(system, input, elf, store, start, n)?;
        }
        let mut end = n - 1;
        while end > 0 {
            swap(system, store, 0, end)?;
            self.sift(system, input, elf, store, 0, end)?;
            end -= 1;
        }
        Ok(())
    }

    fn sift(
        &mut self,
        system: &mut System,
        input: &mut Input,
        elf: &Elf,
        store: &mut Store,
        start: u64,
        end: u64,
    ) -> Result<(), Error> {
        let mut root = start;
        let mut a = [0u8; RECORD];
        let mut b = [0u8; RECORD];
        loop {
            let mut child = 2 * root + 1;
            if child >= end {
                return Ok(());
            }
            if child + 1 < end {
                store.get(system, child, &mut a).map_err(Error::Window)?;
                store
                    .get(system, child + 1, &mut b)
                    .map_err(Error::Window)?;
                if self.before(system, input, elf, &a, &b)? {
                    child += 1;
                }
            }
            store.get(system, root, &mut a).map_err(Error::Window)?;
            store.get(system, child, &mut b).map_err(Error::Window)?;
            if !self.before(system, input, elf, &a, &b)? {
                return Ok(());
            }
            store.set(system, root, &b).map_err(Error::Window)?;
            store.set(system, child, &a).map_err(Error::Window)?;
            root = child;
        }
    }
}

fn swap(system: &mut System, store: &mut Store, i: u64, j: u64) -> Result<(), Error> {
    let mut a = [0u8; RECORD];
    let mut b = [0u8; RECORD];
    store.get(system, i, &mut a).map_err(Error::Window)?;
    store.get(system, j, &mut b).map_err(Error::Window)?;
    store.set(system, i, &b).map_err(Error::Window)?;
    store.set(system, j, &a).map_err(Error::Window)
}

fn compare(a: &[u8], b: &[u8]) -> i32 {
    let mut i = 0;
    while i < a.len() && i < b.len() {
        if a[i] != b[i] {
            return if a[i] < b[i] { -1 } else { 1 };
        }
        i += 1;
    }
    if a.len() == b.len() {
        0
    } else if a.len() < b.len() {
        -1
    } else {
        1
    }
}

fn fail(system: &mut System, file: &[u8], what: &[u8]) -> i32 {
    let _ = system.write(File::ERROR, b"cap-compat-nm: ");
    let _ = system.write(File::ERROR, file);
    let _ = system.write(File::ERROR, b": ");
    let _ = system.write(File::ERROR, what);
    let _ = system.write(File::ERROR, b"\n");
    1
}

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
        Err(_) => return fail(system, directory, b"cannot make a temporary file there"),
    };
    let mut lister = Lister::new(o);
    let mut status = 0;
    let many = inputs.count() > 1;
    let mut k = 0;
    while k < inputs.count() {
        let path = inputs.get(k);
        k += 1;
        let file = match system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => {
                lister.out.flush(system);
                status = fail(system, path, b"No such file");
                continue;
            }
        };
        let mut input = match Input::new(system, file, None, 16) {
            Ok(i) => i,
            Err(_) => {
                system.close(file);
                status = fail(system, path, b"cannot be read");
                continue;
            }
        };
        let mut magic = [0u8; 8];
        let got = Reader::copy(system, &mut input, 0, &mut magic).unwrap_or(0);
        let result = if got == 8 && &magic == b"!<thin>\n" {
            Err(Error::Archive)
        } else if got == 8 && magic == *cap_common_elf::archive::MAGIC {
            members(system, &mut input, &mut lister, &mut store, path)
        } else {
            if many && !o.print_file_name {
                lister.out.put(system, b"\n");
                lister.out.put(system, path);
                lister.out.put(system, b":\n");
            }
            match lister.list(system, &mut input, 0, &mut store, path, b"") {
                Ok(true) => Ok(()),
                Ok(false) => {
                    lister.out.flush(system);
                    let _ = fail(system, path, b"no symbols");
                    Ok(())
                }
                Err(e) => Err(e),
            }
        };
        input.finish();
        system.close(file);
        if let Err(e) = result {
            lister.out.flush(system);
            status = fail(
                system,
                path,
                if e == Error::Archive && got == 8 && &magic == b"!<thin>\n" {
                    b"unsupported: a thin archive (list its members' files instead)"
                } else {
                    b"file format not recognized"
                },
            );
        }
    }
    lister.out.flush(system);
    store.finish(system);
    status
}

fn members(
    system: &mut System,
    input: &mut Input,
    lister: &mut Lister,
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
        if !lister.options.print_file_name {
            lister.out.put(system, b"\n");
            lister.out.put(system, m.name());
            lister.out.put(system, b":\n");
        }
        if !lister.list(system, input, m.data, store, archive_path, m.name())? {
            lister.out.flush(system);
            let _ = fail(system, m.name(), b"no symbols");
        }
    }
    Ok(())
}
