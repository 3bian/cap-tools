// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common_elf::error::Error;
use cap_common_elf::flags::Flags;
use cap_common_elf::reader::Reader;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::segment::Segment;

use crate::flags::{Flag, Flags as Table, Refusal, refuse};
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

pub static FLAGS: [Flag; 34] = [
    Flag::new(b"-O", Style::Separate, TARGET),
    Flag::new(b"--output-target=", Style::Joined, TARGET),
    Flag::new(b"-R", Style::Separate, REMOVE),
    Flag::new(b"--remove-section=", Style::Joined, REMOVE),
    Flag::new(b"-j", Style::Separate, ONLY),
    Flag::new(b"--only-section=", Style::Joined, ONLY),
    Flag::new(b"-S", Style::Single, NOTHING),
    Flag::new(b"--strip-all", Style::Single, NOTHING),
    Flag::new(b"-g", Style::Single, NOTHING),
    Flag::new(b"--strip-debug", Style::Single, NOTHING),
    Flag::new(b"--strip-unneeded", Style::Single, NOTHING),
    Flag::new(b"-I", Style::Separate, NOTHING),
    Flag::new(b"--input-target=", Style::Joined, NOTHING),
    Flag::new(b"--version", Style::Single, VERSION),
    Flag::new(b"-h", Style::Single, HELP),
    Flag::new(b"--help", Style::Single, HELP),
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
    pub remove: [Value; NAMES],
    pub remove_count: usize,
    pub only: [Value; NAMES],
    pub only_count: usize,
    pub input: Option<usize>,
    pub output: Option<usize>,
    pub help: bool,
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
            remove: [(0, 0); NAMES],
            remove_count: 0,
            only: [(0, 0); NAMES],
            only_count: 0,
            input: None,
            output: None,
            help: false,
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
                HELP => self.help = true,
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
    let mut k = 0;
    while k < list.len() {
        if matches(value(line, list[k]), name) {
            return true;
        }
        k += 1;
    }
    false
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

pub fn run(system: &mut System, line: &Words) -> i32 {
    let mut o = Options::new();
    if let Err(r) = o.parse(line) {
        return refuse(system, Tool::Objcopy, line, &r);
    }
    if o.help {
        let _ = system.write(File::OUTPUT, HELP_TEXT);
        return 0;
    }
    if o.version {
        let _ = system.write(File::OUTPUT, b"GNU objcopy (Cap cap-compat-objcopy) ");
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
    if !o.binary {
        let _ = system.write(
            File::ERROR,
            b"cap-compat-objcopy: error[C001]: unsupported: writing ELF (cap-compat-objcopy writes -O binary only)\n",
        );
        return 1;
    }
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
    let mut list = [Piece {
        load: 0,
        offset: 0,
        size: 0,
    }; SECTIONS];
    let count = match pieces(system, &mut input, line, &o, &mut list) {
        Ok(n) => n,
        Err(_) => {
            input.finish();
            system.close(file);
            return fail(system, path, b"file format not recognized");
        }
    };
    let output: &[u8] = match o.output {
        Some(i) => line.get(i),
        None => path,
    };
    let in_place = o.output.is_none() || output == path;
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
    let result = write_image(
        system,
        &mut input,
        &list[..count],
        target,
        o.gap_fill,
        o.pad_to,
    );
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
