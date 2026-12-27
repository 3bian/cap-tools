// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::color::Color;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common_elf::binding::Binding;
use cap_common_elf::error::Error;
use cap_common_elf::flags::Flags;
use cap_common_elf::header::Header;
use cap_common_elf::reader::Reader;
use cap_common_elf::section::Section;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::segment::Segment;
use cap_common_elf::symbol::Symbol;

use crate::flags::{Flag, Flags as Table, Refusal, refuse, write_help_colored};
use crate::gcc::options::{Value, value};
use crate::gcc::probes::BINUTILS;
use crate::style::Style;
use crate::tool::Tool;
use crate::words::Words;

const TARGET: u8 = 1;
const REMOVE: u8 = 2;
const ONLY: u8 = 3;
const NOTHING: u8 = 4;
const VERSION: u8 = 5;
const HELP: u8 = 6;
const GAP_FILL: u8 = 7;
const PAD_TO: u8 = 8;
const STRIP_ALL: u8 = 9;
const STRIP_DEBUG: u8 = 10;
const KEEP_GLOBAL: u8 = 11;
const OUTPUT_FILE: u8 = 12;
const PREFIX_SYMBOLS: u8 = 13;
const PREFIX_ALLOC_SECTIONS: u8 = 14;
const COLOR: u8 = 15;

pub static FLAGS: [Flag; 51] = [
    Flag::new(b"-O", Style::Separate, TARGET),
    Flag::new(b"--output-target=", Style::Joined, TARGET),
    Flag::new(b"-R", Style::Separate, REMOVE),
    Flag::new(b"--remove-section=", Style::Joined, REMOVE),
    Flag::new(b"-j", Style::Separate, ONLY),
    Flag::new(b"--only-section=", Style::Joined, ONLY),
    Flag::new(b"-S", Style::Single, STRIP_ALL),
    Flag::new(b"--strip-all", Style::Single, STRIP_ALL),
    Flag::new(b"-s", Style::Single, STRIP_ALL),
    Flag::new(b"-g", Style::Single, STRIP_DEBUG),
    Flag::new(b"--strip-debug", Style::Single, STRIP_DEBUG),
    Flag::new(b"--strip-unneeded", Style::Single, STRIP_DEBUG),
    Flag::new(b"-G", Style::Separate, KEEP_GLOBAL),
    Flag::new(b"--keep-global-symbol=", Style::Joined, KEEP_GLOBAL),
    Flag::new(b"--keep-global-symbol", Style::Separate, KEEP_GLOBAL),
    Flag::new(b"-o", Style::Separate, OUTPUT_FILE),
    Flag::new(b"--prefix-symbols=", Style::Joined, PREFIX_SYMBOLS),
    Flag::new(b"--prefix-symbols", Style::Separate, PREFIX_SYMBOLS),
    Flag::new(
        b"--prefix-alloc-sections=",
        Style::Joined,
        PREFIX_ALLOC_SECTIONS,
    ),
    Flag::new(
        b"--prefix-alloc-sections",
        Style::Separate,
        PREFIX_ALLOC_SECTIONS,
    ),
    Flag::new(b"--set-section-flags=", Style::Joined, NOTHING),
    Flag::new(b"--set-section-flags", Style::Separate, NOTHING),
    Flag::new(b"-w", Style::Single, NOTHING),
    Flag::new(b"--wildcard", Style::Single, NOTHING),
    Flag::new(b"--strip-unneeded-symbol=", Style::Joined, NOTHING),
    Flag::new(b"--strip-unneeded-symbol", Style::Separate, NOTHING),
    Flag::new(b"-I", Style::Separate, NOTHING),
    Flag::new(b"--input-target=", Style::Joined, NOTHING),
    Flag::new(b"--version", Style::Single, VERSION),
    Flag::new(b"-h", Style::Single, HELP),
    Flag::new(b"--help", Style::Single, HELP),
    Flag::new(b"--color=", Style::Joined, COLOR),
    Flag::new(b"--color", Style::Separate, COLOR),
    Flag::new(b"-V", Style::Single, VERSION),
    Flag::new(b"-v", Style::Single, NOTHING),
    Flag::new(b"--verbose", Style::Single, NOTHING),
    Flag::new(b"-p", Style::Single, NOTHING),
    Flag::new(b"--preserve-dates", Style::Single, NOTHING),
    Flag::new(b"--gap-fill=", Style::Joined, GAP_FILL),
    Flag::new(b"--pad-to=", Style::Joined, PAD_TO),
    Flag::new(b"-K", Style::Separate, NOTHING),
    Flag::new(b"--keep-symbol=", Style::Joined, NOTHING),
    Flag::new(b"--keep-symbol", Style::Separate, NOTHING),
    Flag::new(b"-N", Style::Separate, NOTHING),
    Flag::new(b"--strip-symbol=", Style::Joined, NOTHING),
    Flag::new(b"--strip-symbol", Style::Separate, NOTHING),
    Flag::new(b"-L", Style::Separate, NOTHING),
    Flag::new(b"--localize-symbol=", Style::Joined, NOTHING),
    Flag::new(b"--localize-symbol", Style::Separate, NOTHING),
    Flag::new(b"--only-keep-debug", Style::Single, NOTHING),
    Flag::new(b"--add-gnu-debuglink=", Style::Joined, NOTHING),
];

pub const NAMES: usize = 64;
pub const SECTIONS: usize = 4096;

pub struct Options {
    pub binary: bool,
    pub strip_all: bool,
    pub strip_debug: bool,
    pub remove: [Value; NAMES],
    pub remove_count: usize,
    pub only: [Value; NAMES],
    pub only_count: usize,
    pub keep_global: [Value; NAMES],
    pub keep_global_count: usize,
    pub input: Option<usize>,
    pub output: Option<usize>,
    pub output_flag: Option<Value>,
    pub prefix_symbols: Option<Value>,
    pub prefix_alloc_sections: Option<Value>,
    pub help: bool,
    pub color: Color,
    pub version: bool,
    pub gap_fill: u8,
    pub pad_to: Option<u64>,
}

fn parse_u64(s: &[u8]) -> Option<u64> {
    if s.is_empty() {
        return None;
    }
    let (radix, digits) = if s.len() > 2 && s[0] == b'0' && (s[1] == b'x' || s[1] == b'X') {
        (16u64, &s[2..])
    } else if s.len() > 1 && s[0] == b'0' {
        (8u64, &s[1..])
    } else {
        (10u64, s)
    };
    if digits.is_empty() {
        return None;
    }
    let mut v = 0u64;
    let mut i = 0;
    while i < digits.len() {
        let c = digits[i];
        let d = if c.is_ascii_digit() {
            (c - b'0') as u64
        } else if (b'a'..=b'f').contains(&c) {
            (c - b'a' + 10) as u64
        } else if (b'A'..=b'F').contains(&c) {
            (c - b'A' + 10) as u64
        } else {
            return None;
        };
        if d >= radix {
            return None;
        }
        v = v.checked_mul(radix)?.checked_add(d)?;
        i += 1;
    }
    Some(v)
}

impl Options {
    pub fn new() -> Options {
        Options {
            binary: false,
            strip_all: false,
            strip_debug: false,
            remove: [(0, 0); NAMES],
            remove_count: 0,
            only: [(0, 0); NAMES],
            only_count: 0,
            keep_global: [(0, 0); NAMES],
            keep_global_count: 0,
            input: None,
            output: None,
            output_flag: None,
            prefix_symbols: None,
            prefix_alloc_sections: None,
            help: false,
            color: Color::Automatic,
            version: false,
            gap_fill: 0,
            pad_to: None,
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
                    self.binary = true;
                }
                REMOVE | ONLY => {
                    let full = if f.flag.id == REMOVE {
                        self.remove_count == NAMES
                    } else {
                        self.only_count == NAMES
                    };
                    if full {
                        return Err(Refusal {
                            argument: here,
                            reason: b"too many section names",
                        });
                    }
                    if f.flag.id == REMOVE {
                        self.remove[self.remove_count] = at;
                        self.remove_count += 1;
                    } else {
                        self.only[self.only_count] = at;
                        self.only_count += 1;
                    }
                }
                STRIP_ALL => self.strip_all = true,
                STRIP_DEBUG => self.strip_debug = true,
                KEEP_GLOBAL => {
                    if self.keep_global_count == NAMES {
                        return Err(Refusal {
                            argument: here,
                            reason: b"too many -G symbol names",
                        });
                    }
                    self.keep_global[self.keep_global_count] = at;
                    self.keep_global_count += 1;
                }
                OUTPUT_FILE => self.output_flag = Some(at),
                PREFIX_SYMBOLS => self.prefix_symbols = Some(at),
                PREFIX_ALLOC_SECTIONS => self.prefix_alloc_sections = Some(at),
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
                GAP_FILL => match parse_u64(value(line, at)) {
                    Some(v) => self.gap_fill = (v & 0xff) as u8,
                    None => {
                        return Err(Refusal {
                            argument: here,
                            reason: b"invalid --gap-fill value",
                        });
                    }
                },
                PAD_TO => match parse_u64(value(line, at)) {
                    Some(v) => self.pad_to = Some(v),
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

pub fn matches(pattern: &[u8], name: &[u8]) -> bool {
    let (mut p, mut n) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        if p < pattern.len() && (pattern[p] == b'?' || pattern[p] == name[n]) {
            p += 1;
            n += 1;
        } else if p < pattern.len() && pattern[p] == b'*' {
            star = Some((p, n));
            p += 1;
        } else if let Some((sp, sn)) = star {
            p = sp + 1;
            n = sn + 1;
            star = Some((sp, sn + 1));
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == b'*' {
        p += 1;
    }
    p == pattern.len()
}

fn listed(line: &Words, list: &[Value], name: &[u8]) -> bool {
    let mut matched = false;
    let mut k = 0;
    while k < list.len() {
        let pat = value(line, list[k]);
        if let Some(rest) = pat.strip_prefix(b"!") {
            if matches(rest, name) {
                matched = false;
            }
        } else if matches(pat, name) {
            matched = true;
        }
        k += 1;
    }
    matched
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Piece {
    load: u64,
    offset: u64,
    size: u64,
}

fn fail(system: &mut System, file: &[u8], what: &[u8]) -> i32 {
    let _ = system.write(File::ERROR, b"cap-compat-objcopy: ");
    let _ = system.write(File::ERROR, file);
    let _ = system.write(File::ERROR, b": ");
    let _ = system.write(File::ERROR, what);
    let _ = system.write(File::ERROR, b"\n");
    1
}

fn pieces(
    system: &mut System,
    input: &mut Input,
    line: &Words,
    o: &Options,
    out: &mut [Piece; SECTIONS],
) -> Result<usize, Error> {
    let reader = Reader::new(system, input, 0)?;
    let header = reader.header();
    let names = reader.section(system, input, header.names)?;
    let mut count = 0;
    let mut k = 1;
    while k < header.section_count {
        let s = reader.section(system, input, k)?;
        k += 1;
        if !s.flags.has(Flags::ALLOC) || s.kind == SectionType::Nobits || s.size == 0 {
            continue;
        }
        let mut name = [0u8; 256];
        let n = reader.name(system, input, &names, s.name, &mut name)?;
        let name = &name[..n];
        if listed(line, &o.remove[..o.remove_count], name)
            || o.only_count > 0 && !listed(line, &o.only[..o.only_count], name)
        {
            continue;
        }
        let mut load = s.address;
        let mut g = 0;
        while g < header.segment_count {
            let seg: Segment = reader.segment(system, input, g)?;
            g += 1;
            if seg.kind == Segment::LOAD
                && s.offset >= seg.offset
                && s.offset + s.size <= seg.offset + seg.file_size
            {
                load = seg.physical + (s.offset - seg.offset);
                break;
            }
        }
        if count == SECTIONS {
            return Err(Error::Limit);
        }
        let mut at = count;
        while at > 0 && out[at - 1].load > load {
            out[at] = out[at - 1];
            at -= 1;
        }
        out[at] = Piece {
            load,
            offset: s.offset,
            size: s.size,
        };
        count += 1;
    }
    Ok(count)
}

fn write_image(
    system: &mut System,
    input: &mut Input,
    pieces: &[Piece],
    target: File,
    gap_fill: u8,
    pad_to: Option<u64>,
) -> Result<(), Error> {
    let mut buffer = [0u8; 65536];
    if pieces.is_empty() {
        return Ok(());
    }
    let mut at = pieces[0].load;
    let mut k = 0;
    while k < pieces.len() {
        let p = pieces[k];
        k += 1;
        while at < p.load {
            let gap = p.load - at;
            let n = if gap < buffer.len() as u64 {
                gap as usize
            } else {
                buffer.len()
            };
            let mut z = 0;
            while z < n {
                buffer[z] = gap_fill;
                z += 1;
            }
            if system.write(target, &buffer[..n]).is_err() {
                return Err(Error::Truncated);
            }
            at += n as u64;
        }
        let skip = at - p.load;
        let mut from = p.offset + skip;
        let end = p.offset + p.size;
        while from < end {
            let left = end - from;
            let n = if left < buffer.len() as u64 {
                left as usize
            } else {
                buffer.len()
            };
            let got = Reader::copy(system, input, from, &mut buffer[..n])?;
            if got < n {
                return Err(Error::Truncated);
            }
            if system.write(target, &buffer[..n]).is_err() {
                return Err(Error::Truncated);
            }
            from += n as u64;
            at += n as u64;
        }
    }
    if let Some(end_addr) = pad_to {
        while at < end_addr {
            let gap = end_addr - at;
            let n = if gap < buffer.len() as u64 {
                gap as usize
            } else {
                buffer.len()
            };
            let mut z = 0;
            while z < n {
                buffer[z] = gap_fill;
                z += 1;
            }
            if system.write(target, &buffer[..n]).is_err() {
                return Err(Error::Truncated);
            }
            at += n as u64;
        }
    }
    Ok(())
}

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

fn is_debug_section(name: &[u8]) -> bool {
    name.starts_with(b".debug")
        || name.starts_with(b".zdebug")
        || name.starts_with(b".rela.debug")
        || name.starts_with(b".rel.debug")
        || name.starts_with(b".rela.zdebug")
        || name.starts_with(b".rel.zdebug")
}

fn align_up(v: u64, a: u64) -> u64 {
    if a <= 1 {
        return v;
    }
    let r = v % a;
    if r == 0 { v } else { v + (a - r) }
}

fn copy_range(
    system: &mut System,
    input: &mut Input,
    from: u64,
    len: u64,
    target: File,
) -> Result<(), Error> {
    let mut buffer = [0u8; 65536];
    let mut at = from;
    let end = from + len;
    while at < end {
        let left = end - at;
        let n = if left < buffer.len() as u64 {
            left as usize
        } else {
            buffer.len()
        };
        let got = Reader::copy(system, input, at, &mut buffer[..n])?;
        if got < n {
            return Err(Error::Truncated);
        }
        if system.write(target, &buffer[..n]).is_err() {
            return Err(Error::Truncated);
        }
        at += n as u64;
    }
    Ok(())
}

fn write_zeros(system: &mut System, target: File, mut count: u64) -> Result<(), Error> {
    let zeros = [0u8; 4096];
    while count > 0 {
        let n = if count < zeros.len() as u64 {
            count as usize
        } else {
            zeros.len()
        };
        if system.write(target, &zeros[..n]).is_err() {
            return Err(Error::Truncated);
        }
        count -= n as u64;
    }
    Ok(())
}

fn rewrite_symtab(
    system: &mut System,
    input: &mut Input,
    reader: &Reader,
    secs: (&Section, &Section),
    line: &Words,
    o: &Options,
    target: File,
) -> Result<u32, Error> {
    let (sym_sec, str_sec) = secs;
    let bits = reader.header().bits;
    let size = Symbol::size(bits);
    let count = sym_sec.size / size as u64;
    let mut syms = [Symbol::new(0, Binding::Local, 0, 0, 0); 64];
    let mut name = [0u8; 256];
    let mut bytes = [0u8; 24];
    let mut local_count = 0u32;

    // Pass 1: emit all local symbols (originally local, or defined globals/weaks not matching -G).
    let mut i = 0u64;
    while i < count {
        let got = reader.symbols(system, input, sym_sec, i, &mut syms)?;
        if got == 0 {
            break;
        }
        let mut j = 0;
        while j < got {
            let mut s = syms[j];
            let keep_global = if s.binding == Binding::Local {
                false
            } else if s.section == Symbol::UNDEFINED {
                true
            } else {
                match reader.name(system, input, str_sec, s.name, &mut name) {
                    Ok(n) => listed(line, &o.keep_global[..o.keep_global_count], &name[..n]),
                    Err(_) => false,
                }
            };
            if !keep_global {
                s.binding = Binding::Local;
                let n = s.write(bits, &mut bytes)?;
                if system.write(target, &bytes[..n]).is_err() {
                    return Err(Error::Truncated);
                }
                local_count += 1;
            }
            j += 1;
        }
        i += got as u64;
    }

    // Pass 2: emit all remaining non-local symbols.
    i = 0;
    while i < count {
        let got = reader.symbols(system, input, sym_sec, i, &mut syms)?;
        if got == 0 {
            break;
        }
        let mut j = 0;
        while j < got {
            let s = syms[j];
            let keep_global = if s.binding == Binding::Local {
                false
            } else if s.section == Symbol::UNDEFINED {
                true
            } else {
                match reader.name(system, input, str_sec, s.name, &mut name) {
                    Ok(n) => listed(line, &o.keep_global[..o.keep_global_count], &name[..n]),
                    Err(_) => false,
                }
            };
            if keep_global {
                let n = s.write(bits, &mut bytes)?;
                if system.write(target, &bytes[..n]).is_err() {
                    return Err(Error::Truncated);
                }
            }
            j += 1;
        }
        i += got as u64;
    }

    Ok(local_count)
}

fn prefix_symtab(
    system: &mut System,
    input: &mut Input,
    reader: &Reader,
    secs: (&Section, &Section),
    prefix: &[u8],
    files: (File, File),
) -> Result<u64, Error> {
    let (sym_sec, str_sec) = secs;
    let (target, str_out) = files;
    let bits = reader.header().bits;
    let size = Symbol::size(bits);
    let count = sym_sec.size / size as u64;
    let mut syms = [Symbol::new(0, Binding::Local, 0, 0, 0); 64];
    let mut name = [0u8; 256];
    let mut bytes = [0u8; 24];
    if system.write(str_out, &[0u8]).is_err() {
        return Err(Error::Truncated);
    }
    let mut str_pos = 1u64;
    let mut i = 0u64;
    while i < count {
        let got = reader.symbols(system, input, sym_sec, i, &mut syms)?;
        if got == 0 {
            break;
        }
        let mut j = 0;
        while j < got {
            let mut s = syms[j];
            if s.name != 0 {
                let n = reader
                    .name(system, input, str_sec, s.name, &mut name)
                    .unwrap_or(0);
                s.name = str_pos as u32;
                let add_prefix = n > 0 && s.kind != Symbol::SECTION && s.kind != Symbol::FILE;
                if add_prefix {
                    if system.write(str_out, prefix).is_err() {
                        return Err(Error::Truncated);
                    }
                    str_pos += prefix.len() as u64;
                }
                if n > 0 {
                    if system.write(str_out, &name[..n]).is_err() {
                        return Err(Error::Truncated);
                    }
                    str_pos += n as u64;
                }
                if system.write(str_out, &[0u8]).is_err() {
                    return Err(Error::Truncated);
                }
                str_pos += 1;
            }
            let wn = s.write(bits, &mut bytes)?;
            if system.write(target, &bytes[..wn]).is_err() {
                return Err(Error::Truncated);
            }
            j += 1;
        }
        i += got as u64;
    }
    Ok(str_pos)
}

fn copy_file_to(system: &mut System, from: File, to: File) -> Result<(), Error> {
    if system.seek(from, 0).is_err() {
        return Err(Error::Truncated);
    }
    let mut buffer = [0u8; 65536];
    loop {
        match system.read(from, &mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                if system.write(to, &buffer[..n]).is_err() {
                    return Err(Error::Truncated);
                }
            }
            Err(_) => return Err(Error::Truncated),
        }
    }
    Ok(())
}

fn write_elf(
    system: &mut System,
    input: &mut Input,
    line: &Words,
    o: &Options,
    target: File,
) -> Result<(), Error> {
    let reader = Reader::new(system, input, 0)?;
    let header = reader.header();
    let bits = header.bits;
    let total = header.section_count as usize;
    if total > SECTIONS {
        return Err(Error::Limit);
    }
    let names_sec = if header.section_count > 0 {
        Some(reader.section(system, input, header.names)?)
    } else {
        None
    };

    // Identify .strtab linked by SHT_SYMTAB so -S can strip it without stripping .dynstr/.shstrtab.
    let mut symtab_strtab = u32::MAX;
    let mut k = 1u32;
    while k < header.section_count {
        let s = reader.section(system, input, k)?;
        if s.kind == SectionType::Symtab {
            symtab_strtab = s.link;
            break;
        }
        k += 1;
    }

    let mut old_to_new = [0u32; SECTIONS];
    let mut keep_flag = [false; SECTIONS];
    let mut alloc_flag = [false; SECTIONS];
    keep_flag[0] = true;
    k = 1;
    while k < header.section_count {
        let s = reader.section(system, input, k)?;
        alloc_flag[k as usize] = s.flags.has(Flags::ALLOC);
        let mut name_buf = [0u8; 256];
        let name_len = match &names_sec {
            Some(ns) => reader
                .name(system, input, ns, s.name, &mut name_buf)
                .unwrap_or(0),
            None => 0,
        };
        let name = &name_buf[..name_len];
        let drop_it = k != header.names
            && ((o.strip_all
                && (s.kind == SectionType::Symtab
                    || s.kind == SectionType::SymtabShndx
                    || k == symtab_strtab
                    || is_debug_section(name)))
                || (o.strip_debug && is_debug_section(name))
                || listed(line, &o.remove[..o.remove_count], name)
                || (o.only_count > 0
                    && !listed(line, &o.only[..o.only_count], name)
                    && s.kind != SectionType::Symtab
                    && k != symtab_strtab));
        if !drop_it {
            keep_flag[k as usize] = true;
        }
        k += 1;
    }
    // Drop relocation sections targeting dropped sections.
    k = 1;
    while k < header.section_count {
        if keep_flag[k as usize] {
            let s = reader.section(system, input, k)?;
            if (s.kind == SectionType::Rela || s.kind == SectionType::Rel)
                && s.info > 0
                && (s.info as usize) < total
                && !keep_flag[s.info as usize]
            {
                keep_flag[k as usize] = false;
            }
        }
        k += 1;
    }
    let mut kept = 1u32;
    k = 1;
    while k < header.section_count {
        if keep_flag[k as usize] {
            old_to_new[k as usize] = kept;
            kept += 1;
        }
        k += 1;
    }

    // Preserve ELF header, PHDRs, and all PT_LOAD bytes at their exact offsets when PHDRs exist.
    let mut prefix_end = Header::size(bits) as u64;
    if header.segment_count > 0 {
        let ph_end = header.segments + header.segment_count as u64 * Segment::size(bits) as u64;
        if ph_end > prefix_end {
            prefix_end = ph_end;
        }
        let mut g = 0u32;
        while g < header.segment_count {
            let seg = reader.segment(system, input, g)?;
            if seg.kind == Segment::LOAD && seg.offset + seg.file_size > prefix_end {
                prefix_end = seg.offset + seg.file_size;
            }
            g += 1;
        }
    }
    copy_range(system, input, 0, prefix_end, target)?;
    let mut pos = prefix_end;

    // Collect updated section headers and emit non-ALLOC sections (or all sections for .o files).
    let mut out_secs = [Section::new(0, SectionType::Null, Flags::new(0), 0, 0); SECTIONS];
    let mut new_to_old = [0u32; SECTIONS];
    let mut out_idx = 1usize;
    let mut deferred_strtab_out: usize = 0;
    let mut deferred_shstrtab_out: usize = 0;
    let mut new_strtab_file: Option<File> = None;
    let mut new_strtab_size = 0u64;

    k = 1;
    while k < header.section_count {
        if !keep_flag[k as usize] {
            k += 1;
            continue;
        }
        let mut s = reader.section(system, input, k)?;
        let inside_prefix = header.segment_count > 0
            && s.kind != SectionType::Nobits
            && s.flags.has(Flags::ALLOC)
            && s.offset + s.size <= prefix_end;
        let orig_sec = s;
        if k == symtab_strtab && o.prefix_symbols.is_some() {
            deferred_strtab_out = out_idx;
        } else if k == header.names && o.prefix_alloc_sections.is_some() {
            deferred_shstrtab_out = out_idx;
        } else if !inside_prefix && s.kind != SectionType::Nobits {
            let aligned = align_up(pos, s.align.max(1));
            if aligned > pos {
                write_zeros(system, target, aligned - pos)?;
                pos = aligned;
            }
            s.offset = pos;
            if s.kind == SectionType::Symtab && s.link < header.section_count {
                if let Some(pv) = o.prefix_symbols {
                    let str_sec = reader.section(system, input, s.link)?;
                    let tmp = match system.open(b".", Access::Temporary) {
                        Ok(f) => f,
                        Err(_) => return Err(Error::Truncated),
                    };
                    let pref = value(line, pv);
                    match prefix_symtab(
                        system,
                        input,
                        &reader,
                        (&orig_sec, &str_sec),
                        pref,
                        (target, tmp),
                    ) {
                        Ok(sz) => {
                            new_strtab_file = Some(tmp);
                            new_strtab_size = sz;
                        }
                        Err(e) => {
                            system.close(tmp);
                            return Err(e);
                        }
                    }
                } else if o.keep_global_count > 0 {
                    let str_sec = reader.section(system, input, s.link)?;
                    let new_info = rewrite_symtab(
                        system,
                        input,
                        &reader,
                        (&orig_sec, &str_sec),
                        line,
                        o,
                        target,
                    )?;
                    s.info = new_info;
                } else if s.size > 0 {
                    copy_range(system, input, orig_sec.offset, s.size, target)?;
                }
            } else if s.size > 0 {
                copy_range(system, input, orig_sec.offset, s.size, target)?;
            }
            pos += s.size;
        }
        if s.link > 0 && (s.link as usize) < total {
            s.link = old_to_new[s.link as usize];
        }
        if (s.kind == SectionType::Rela || s.kind == SectionType::Rel)
            && s.info > 0
            && (s.info as usize) < total
        {
            s.info = old_to_new[s.info as usize];
        }
        out_secs[out_idx] = s;
        new_to_old[out_idx] = k;
        out_idx += 1;
        k += 1;
    }

    if deferred_strtab_out != 0 {
        if let Some(tmp) = new_strtab_file {
            out_secs[deferred_strtab_out].offset = pos;
            out_secs[deferred_strtab_out].size = new_strtab_size;
            let res = copy_file_to(system, tmp, target);
            system.close(tmp);
            res?;
            pos += new_strtab_size;
        } else {
            let orig_k = new_to_old[deferred_strtab_out];
            let orig_s = reader.section(system, input, orig_k)?;
            out_secs[deferred_strtab_out].offset = pos;
            if orig_s.size > 0 {
                copy_range(system, input, orig_s.offset, orig_s.size, target)?;
            }
            pos += orig_s.size;
        }
    } else if let Some(tmp) = new_strtab_file {
        system.close(tmp);
    }

    if deferred_shstrtab_out != 0
        && let Some(pv) = o.prefix_alloc_sections
        && let Some(ns) = &names_sec
    {
        let pref = value(line, pv);
        let shstr_off = pos;
        if system.write(target, &[0u8]).is_err() {
            return Err(Error::Truncated);
        }
        let mut shstr_len = 1u64;
        let mut si = 1usize;
        while si < out_idx {
            let orig_k = new_to_old[si];
            let orig_s = reader.section(system, input, orig_k)?;
            let mut nbuf = [0u8; 256];
            let nn = reader
                .name(system, input, ns, orig_s.name, &mut nbuf)
                .unwrap_or(0);
            let orig_name = &nbuf[..nn];
            out_secs[si].name = shstr_len as u32;
            let is_alloc = alloc_flag[orig_k as usize];
            let is_rela_alloc = (orig_s.kind == SectionType::Rela
                || orig_s.kind == SectionType::Rel)
                && (orig_s.info as usize) < total
                && alloc_flag[orig_s.info as usize];
            if is_alloc {
                if system.write(target, pref).is_err() || system.write(target, orig_name).is_err() {
                    return Err(Error::Truncated);
                }
                shstr_len += (pref.len() + nn) as u64;
            } else if is_rela_alloc && orig_name.starts_with(b".rela") {
                if system.write(target, b".rela").is_err()
                    || system.write(target, pref).is_err()
                    || system.write(target, &orig_name[5..]).is_err()
                {
                    return Err(Error::Truncated);
                }
                shstr_len += (pref.len() + nn) as u64;
            } else if is_rela_alloc && orig_name.starts_with(b".rel") {
                if system.write(target, b".rel").is_err()
                    || system.write(target, pref).is_err()
                    || system.write(target, &orig_name[4..]).is_err()
                {
                    return Err(Error::Truncated);
                }
                shstr_len += (pref.len() + nn) as u64;
            } else {
                if nn > 0 && system.write(target, orig_name).is_err() {
                    return Err(Error::Truncated);
                }
                shstr_len += nn as u64;
            }
            if system.write(target, &[0u8]).is_err() {
                return Err(Error::Truncated);
            }
            shstr_len += 1;
            si += 1;
        }
        out_secs[deferred_shstrtab_out].offset = shstr_off;
        out_secs[deferred_shstrtab_out].size = shstr_len;
        pos += shstr_len;
    }

    let sh_align = if bits == 64 { 8 } else { 4 };
    let shoff = align_up(pos, sh_align);
    if shoff > pos {
        write_zeros(system, target, shoff - pos)?;
    }

    let mut new_header = header;
    new_header.sections = shoff;
    new_header.section_count = kept;
    new_header.names = if (header.names as usize) < total {
        old_to_new[header.names as usize]
    } else {
        0
    };

    let mut sh_buf = [0u8; 64];
    let mut si = 0usize;
    while si < out_idx {
        let n = out_secs[si].write(bits, &mut sh_buf)?;
        if system.write(target, &sh_buf[..n]).is_err() {
            return Err(Error::Truncated);
        }
        si += 1;
    }

    if system.seek(target, 0).is_err() {
        return Err(Error::Truncated);
    }
    let mut eh_buf = [0u8; 64];
    let ehn = new_header.write(&mut eh_buf)?;
    if system.write(target, &eh_buf[..ehn]).is_err() {
        return Err(Error::Truncated);
    }
    Ok(())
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
        o.strip_all = true;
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
        Err(_) => return fail(system, path, b"No such file"),
    };
    let mut input = match Input::new(system, file, None, 16) {
        Ok(i) => i,
        Err(_) => {
            system.close(file);
            return fail(system, path, b"cannot be read");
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
            return fail(system, output, b"cannot be written");
        }
    };
    let result = if o.binary {
        let mut list = [Piece {
            load: 0,
            offset: 0,
            size: 0,
        }; SECTIONS];
        match pieces(system, &mut input, line, &o, &mut list) {
            Ok(count) => write_image(
                system,
                &mut input,
                &list[..count],
                target,
                o.gap_fill,
                o.pad_to,
            ),
            Err(e) => Err(e),
        }
    } else {
        write_elf(system, &mut input, line, &o, target)
    };
    input.finish();
    system.close(file);
    if result.is_err() {
        system.close(target);
        return fail(system, output, b"cannot be written");
    }
    if in_place && copy_back(system, target, output).is_err() {
        system.close(target);
        return fail(system, output, b"cannot be written");
    }
    system.close(target);
    0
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
