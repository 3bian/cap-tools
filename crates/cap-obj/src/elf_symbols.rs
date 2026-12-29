// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common_elf::binding::Binding;
use cap_common_elf::error::Error;
use cap_common_elf::flags::Flags;
use cap_common_elf::reader::Reader;
use cap_common_elf::section::Section;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::symbol::Symbol;

pub struct ElfSymbols {
    bits: u32,
    names: Section,
    reader: Reader,
    strings: Section,
    symbols: Section,
}

impl ElfSymbols {
    pub fn bits(&self) -> u32 {
        self.bits
    }

    pub fn count(&self) -> u64 {
        let size = Symbol::size(self.bits) as u64;
        self.symbols.size / size
    }

    pub fn is_indexed(s: &Symbol) -> bool {
        let global = s.binding == Binding::Global
            || s.binding == Binding::Weak
            || s.binding == Binding::Other(10);
        global
            && s.section != Symbol::UNDEFINED
            && s.kind != Symbol::SECTION
            && s.kind != Symbol::FILE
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

    pub fn name(
        &self,
        system: &mut System,
        input: &mut Input,
        offset: u32,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        self.reader.name(system, input, &self.strings, offset, out)
    }

    pub fn open(
        system: &mut System,
        input: &mut Input,
        base: u64,
    ) -> Result<Option<ElfSymbols>, Error> {
        ElfSymbols::open_kind(system, input, base, false)
    }

    pub fn open_kind(
        system: &mut System,
        input: &mut Input,
        base: u64,
        dynamic: bool,
    ) -> Result<Option<ElfSymbols>, Error> {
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
                return Ok(Some(ElfSymbols {
                    bits: header.bits,
                    names,
                    reader,
                    strings,
                    symbols: s,
                }));
            }
            k += 1;
        }
        Ok(None)
    }

    pub fn reader(&self) -> &Reader {
        &self.reader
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
