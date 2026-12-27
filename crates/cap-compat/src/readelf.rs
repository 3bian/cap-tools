// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::color::Color;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_common::window::input::Input;
use cap_common_elf::reader::Reader;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::relocation_type::RelocationType;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::symbol::Symbol;

use crate::flags::{Flag, Flags as Table, Refusal, refuse, write_error_parts, write_help_colored};
use crate::gcc::options::{Value, value};
use crate::gcc::probes::BINUTILS;
use crate::nm::options::Out;
use crate::style::Style;
use crate::tool::Tool;
use crate::words::Words;

const RELOCS: u8 = 1;
const HEADERS: u8 = 2;
const SECTIONS: u8 = 3;
const SEGMENTS: u8 = 4;
const SYMS: u8 = 5;
const WIDE: u8 = 6;
const VERSION: u8 = 7;
const HELP: u8 = 8;
const ALL: u8 = 9;
const NOTHING: u8 = 10;
const COLOR: u8 = 11;

static FLAGS: [Flag; 24] = [
    Flag::new(b"-r", Style::Single, RELOCS),
    Flag::new(b"--relocs", Style::Single, RELOCS),
    Flag::new(b"-h", Style::Single, HEADERS),
    Flag::new(b"--file-header", Style::Single, HEADERS),
    Flag::new(b"-S", Style::Single, SECTIONS),
    Flag::new(b"--section-headers", Style::Single, SECTIONS),
    Flag::new(b"--sections", Style::Single, SECTIONS),
    Flag::new(b"-l", Style::Single, SEGMENTS),
    Flag::new(b"--program-headers", Style::Single, SEGMENTS),
    Flag::new(b"--segments", Style::Single, SEGMENTS),
    Flag::new(b"-s", Style::Single, SYMS),
    Flag::new(b"--syms", Style::Single, SYMS),
    Flag::new(b"--symbols", Style::Single, SYMS),
    Flag::new(b"-W", Style::Single, WIDE),
    Flag::new(b"--wide", Style::Single, WIDE),
    Flag::new(b"-a", Style::Single, ALL),
    Flag::new(b"--all", Style::Single, ALL),
    Flag::new(b"-v", Style::Single, VERSION),
    Flag::new(b"--version", Style::Single, VERSION),
    Flag::new(b"-H", Style::Single, HELP),
    Flag::new(b"--help", Style::Single, HELP),
    Flag::new(b"--color=", Style::Joined, COLOR),
    Flag::new(b"--color", Style::Separate, COLOR),
    Flag::new(b"-d", Style::Single, NOTHING),
];

struct Options {
    relocs: bool,
    headers: bool,
    sections: bool,
    segments: bool,
    syms: bool,
    version: bool,
    help: bool,
    color: Color,
}

impl Options {
    fn new() -> Options {
        Options {
            relocs: false,
            headers: false,
            sections: false,
            segments: false,
            syms: false,
            version: false,
            help: false,
            color: Color::Automatic,
        }
    }

    fn set(&mut self, id: u8) {
        match id {
            RELOCS => self.relocs = true,
            HEADERS => self.headers = true,
            SECTIONS => self.sections = true,
            SEGMENTS => self.segments = true,
            SYMS => self.syms = true,
            ALL => {
                self.headers = true;
                self.sections = true;
                self.segments = true;
                self.syms = true;
                self.relocs = true;
            }
            VERSION => self.version = true,
            HELP => self.help = true,
            _ => {}
        }
    }

    fn parse(&mut self, line: &Words, inputs: &mut Words) -> Result<(), Refusal> {
        let flags = Table::new(&FLAGS);
        let mut i = 0;
        while i < line.count() {
            let a = line.get(i);
            let here = i;
            i += 1;
            if a.is_empty() || a[0] != b'-' {
                inputs.add(a);
                continue;
            }
            if let Some(f) = flags.find(a) {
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
                if f.flag.id == COLOR {
                    match Color::parse(value(line, at)) {
                        Some(c) => self.color = c,
                        None => {
                            return Err(Refusal {
                                argument: here,
                                reason: b"--color takes auto, always or never",
                            });
                        }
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

const HELP_TEXT: &[u8] = b"\
Usage: cap-compat-readelf [options] elf-file...
Cap readelf-compatible ELF inspector.
Options:
  -a, --all                Display all ELF information
  -h, --file-header        Display the ELF file header
  -l, --program-headers    Display the program headers
  -S, --section-headers    Display the section headers
  -s, --syms               Display the symbol table
  -r, --relocs             Display the relocations
  -W, --wide               Allow output width to exceed 80 characters
  -v, --version            Print version information
  -H, --help               Show this usage summary
";

fn print_relocs(system: &mut System, input: &mut Input, reader: &Reader, out: &mut Out) {
    let header = reader.header();
    let bits = header.bits;
    let digits = if bits == 64 { 16 } else { 8 };
    let names = match reader.section(system, input, header.names) {
        Ok(s) => s,
        Err(_) => return,
    };
    let mut found_any = false;
    let mut k = 1u32;
    while k < header.section_count {
        let sec = match reader.section(system, input, k) {
            Ok(s) => s,
            Err(_) => {
                k += 1;
                continue;
            }
        };
        if sec.kind == SectionType::Rela {
            let size = Relocation::size(bits) as u64;
            let count = sec.size.checked_div(size).unwrap_or(0);
            found_any = true;
            let mut sname = [0u8; 256];
            let sn = reader
                .name(system, input, &names, sec.name, &mut sname)
                .unwrap_or(0);
            out.put(system, b"\nRelocation section '");
            out.put(system, &sname[..sn]);
            out.put(system, b"' at offset 0x");
            out.hex(system, sec.offset, 8);
            out.put(system, b" contains ");
            let mut dbuf = [0u8; 24];
            let dn = decimal(count, &mut dbuf);
            out.put(system, &dbuf[..dn]);
            out.put(system, b" entries:\n");
            let mut rels = [Relocation::new(0, 0, RelocationType::None, 0); 64];
            let mut i = 0u64;
            while i < count {
                let got = match reader.relocations(system, input, &sec, i, &mut rels) {
                    Ok(n) => n,
                    Err(_) => break,
                };
                if got == 0 {
                    break;
                }
                let mut j = 0;
                while j < got {
                    let r = rels[j];
                    out.hex(system, r.offset, digits);
                    out.put(system, b"  ");
                    out.hex(system, r.kind.number() as u64, digits);
                    out.put(system, b" R_RISCV_");
                    out.put(system, r.kind.name());
                    out.put(system, b"\n");
                    j += 1;
                }
                i += got as u64;
            }
        }
        k += 1;
    }
    if !found_any {
        out.put(system, b"\nThere are no relocations in this file.\n");
    }
}

fn print_headers(system: &mut System, reader: &Reader, out: &mut Out) {
    let h = reader.header();
    out.put(
        system,
        b"ELF Header:\n  Class:                             ",
    );
    out.put(system, if h.bits == 64 { b"ELF64\n" } else { b"ELF32\n" });
    out.put(system, b"  Entry point address:               0x");
    out.hex(system, h.entry, if h.bits == 64 { 16 } else { 8 });
    out.put(system, b"\n");
}

fn print_sections(system: &mut System, input: &mut Input, reader: &Reader, out: &mut Out) {
    let h = reader.header();
    let names = match reader.section(system, input, h.names) {
        Ok(s) => s,
        Err(_) => return,
    };
    out.put(system, b"Section Headers:\n");
    let mut k = 0u32;
    while k < h.section_count {
        if let Ok(sec) = reader.section(system, input, k) {
            let mut sname = [0u8; 256];
            let sn = reader
                .name(system, input, &names, sec.name, &mut sname)
                .unwrap_or(0);
            let mut dbuf = [0u8; 16];
            let dn = decimal(k as u64, &mut dbuf);
            out.put(system, b"  [");
            out.put(system, &dbuf[..dn]);
            out.put(system, b"] ");
            out.put(system, &sname[..sn]);
            out.put(system, b" 0x");
            out.hex(system, sec.address, if h.bits == 64 { 16 } else { 8 });
            out.put(system, b" 0x");
            out.hex(system, sec.size, 8);
            out.put(system, b"\n");
        }
        k += 1;
    }
}

fn print_segments(system: &mut System, input: &mut Input, reader: &Reader, out: &mut Out) {
    let h = reader.header();
    out.put(system, b"Program Headers:\n");
    let mut k = 0u32;
    while k < h.segment_count {
        if let Ok(seg) = reader.segment(system, input, k) {
            out.put(system, b"  TYPE=");
            let mut dbuf = [0u8; 16];
            let dn = decimal(seg.kind as u64, &mut dbuf);
            out.put(system, &dbuf[..dn]);
            out.put(system, b" vaddr=0x");
            out.hex(system, seg.address, if h.bits == 64 { 16 } else { 8 });
            out.put(system, b" paddr=0x");
            out.hex(system, seg.physical, if h.bits == 64 { 16 } else { 8 });
            out.put(system, b" filesz=0x");
            out.hex(system, seg.file_size, 8);
            out.put(system, b" memsz=0x");
            out.hex(system, seg.memory_size, 8);
            out.put(system, b"\n");
        }
        k += 1;
    }
}

fn print_syms(system: &mut System, input: &mut Input, reader: &Reader, out: &mut Out) {
    let h = reader.header();
    let bits = h.bits;
    let digits = if bits == 64 { 16 } else { 8 };
    let mut k = 1u32;
    while k < h.section_count {
        if let Ok(sec) = reader.section(system, input, k)
            && (sec.kind == SectionType::Symtab || sec.kind == SectionType::Dynsym)
            && sec.link < h.section_count
            && let Ok(strs) = reader.section(system, input, sec.link)
        {
            let size = Symbol::size(bits) as u64;
            let count = sec.size.checked_div(size).unwrap_or(0);
            let mut syms = [Symbol::new(0, cap_common_elf::binding::Binding::Local, 0, 0, 0); 64];
            let mut i = 0u64;
            while i < count {
                let got = match reader.symbols(system, input, &sec, i, &mut syms) {
                    Ok(n) => n,
                    Err(_) => break,
                };
                if got == 0 {
                    break;
                }
                let mut j = 0;
                while j < got {
                    let s = syms[j];
                    let mut nbuf = [0u8; 256];
                    let nn = reader
                        .name(system, input, &strs, s.name, &mut nbuf)
                        .unwrap_or(0);
                    out.hex(system, s.value, digits);
                    out.put(system, b" ");
                    out.put(system, &nbuf[..nn]);
                    out.put(system, b"\n");
                    j += 1;
                }
                i += got as u64;
            }
        }
        k += 1;
    }
}

pub fn run(system: &mut System, line: &Words) -> i32 {
    let mut o = Options::new();
    let mut inputs = Words::new();
    if let Err(r) = o.parse(line, &mut inputs) {
        return refuse(system, Tool::Readelf, line, &r);
    }
    if o.help {
        write_help_colored(system, o.color, HELP_TEXT);
        return 0;
    }
    if o.version {
        let _ = system.write(File::OUTPUT, b"GNU readelf (Cap cap-compat-readelf) ");
        let _ = system.write(File::OUTPUT, BINUTILS);
        let _ = system.write(File::OUTPUT, b"\n");
        return 0;
    }
    if inputs.count() == 0 {
        write_error_parts(
            system,
            b"cap-compat-readelf",
            o.color,
            b"",
            &[b"no input file"],
        );
        return 1;
    }
    let mut out = Out::new();
    let mut i = 0;
    while i < inputs.count() {
        let path = inputs.get(i);
        i += 1;
        let file = match system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => {
                let _ = system.write(File::ERROR, b"cap-compat-readelf: ");
                let _ = system.write(File::ERROR, path);
                let _ = system.write(File::ERROR, b": No such file\n");
                return 1;
            }
        };
        let mut input = match Input::new(system, file, None, 16) {
            Ok(inp) => inp,
            Err(_) => {
                system.close(file);
                return 1;
            }
        };
        let reader = match Reader::new(system, &mut input, 0) {
            Ok(r) => r,
            Err(_) => {
                input.finish();
                system.close(file);
                let _ = system.write(File::ERROR, b"cap-compat-readelf: ");
                let _ = system.write(File::ERROR, path);
                let _ = system.write(File::ERROR, b": Not an ELF file\n");
                return 1;
            }
        };
        if o.headers {
            print_headers(system, &reader, &mut out);
        }
        if o.segments {
            print_segments(system, &mut input, &reader, &mut out);
        }
        if o.sections {
            print_sections(system, &mut input, &reader, &mut out);
        }
        if o.relocs {
            print_relocs(system, &mut input, &reader, &mut out);
        }
        if o.syms {
            print_syms(system, &mut input, &reader, &mut out);
        }
        input.finish();
        system.close(file);
    }
    out.flush(system);
    0
}

pub fn run_objdump(system: &mut System, line: &Words) -> i32 {
    let mut relocs = false;
    let mut headers = false;
    let mut sections = false;
    let mut syms = false;
    let mut version = false;
    let mut help = false;
    let mut color = Color::Automatic;
    let mut inputs = Words::new();
    let mut i = 0;
    while i < line.count() {
        let a = line.get(i);
        let here = i;
        i += 1;
        if a == b"--color" {
            if i < line.count()
                && let Some(c) = Color::parse(line.get(i))
            {
                color = c;
                i += 1;
                continue;
            }
            return refuse(
                system,
                Tool::Objdump,
                line,
                &Refusal {
                    argument: here,
                    reason: b"--color takes auto, always or never",
                },
            );
        } else if a.starts_with(b"--color=") {
            match Color::parse(&a[8..]) {
                Some(c) => color = c,
                None => {
                    return refuse(
                        system,
                        Tool::Objdump,
                        line,
                        &Refusal {
                            argument: here,
                            reason: b"--color takes auto, always or never",
                        },
                    );
                }
            }
        } else if a == b"-r" || a == b"--reloc" {
            relocs = true;
        } else if a == b"-f" || a == b"--file-headers" {
            headers = true;
        } else if a == b"-h" || a == b"--section-headers" || a == b"--headers" {
            sections = true;
        } else if a == b"-t" || a == b"--syms" {
            syms = true;
        } else if a == b"-v" || a == b"-V" || a == b"--version" {
            version = true;
        } else if a == b"-H" || a == b"--help" {
            help = true;
        } else if a.is_empty() || a[0] != b'-' {
            inputs.add(a);
        } else {
            return refuse(
                system,
                Tool::Objdump,
                line,
                &Refusal {
                    argument: here,
                    reason: b"",
                },
            );
        }
    }
    if help {
        write_help_colored(
            system,
            color,
            b"Usage: cap-compat-objdump [-r|-f|-h|-t|-V] file...\n",
        );
        return 0;
    }
    if version {
        let _ = system.write(File::OUTPUT, b"GNU objdump (Cap cap-compat-objdump) ");
        let _ = system.write(File::OUTPUT, BINUTILS);
        let _ = system.write(File::OUTPUT, b"\n");
        return 0;
    }
    let mut out = Out::new();
    let mut k = 0;
    while k < inputs.count() {
        let path = inputs.get(k);
        k += 1;
        let file = match system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => {
                let _ = system.write(File::ERROR, b"cap-compat-objdump: ");
                let _ = system.write(File::ERROR, path);
                let _ = system.write(File::ERROR, b": No such file\n");
                return 1;
            }
        };
        let mut input = match Input::new(system, file, None, 16) {
            Ok(inp) => inp,
            Err(_) => {
                system.close(file);
                return 1;
            }
        };
        let reader = match Reader::new(system, &mut input, 0) {
            Ok(r) => r,
            Err(_) => {
                input.finish();
                system.close(file);
                return 1;
            }
        };
        if headers {
            print_headers(system, &reader, &mut out);
        }
        if sections {
            print_sections(system, &mut input, &reader, &mut out);
        }
        if relocs {
            print_relocs(system, &mut input, &reader, &mut out);
        }
        if syms {
            print_syms(system, &mut input, &reader, &mut out);
        }
        input.finish();
        system.close(file);
    }
    out.flush(system);
    0
}
