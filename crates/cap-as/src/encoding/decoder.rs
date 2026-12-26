// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::number;
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_common_elf::binding::Binding;
use cap_common_elf::flags::Flags;
use cap_common_elf::reader::Reader;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::relocation_type::{Number, RelocationType};
use cap_common_elf::section::Section;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::symbol::Symbol as ElfSymbol;
use cap_common_riscv::csr as csrs;
use cap_common_riscv::encoding::order::{self, Role, SP, of};
use cap_common_riscv::encoding::registers;
use cap_common_riscv::tables::operand::Class;

use super::encoder::pc_relative;
use crate::assembler::Assembler;
use crate::fault::Fault;
use crate::syntax::statement::Operator;

const MADE: usize = 4096;
const SECTIONS: usize = 256;
const LINE: usize = 1024;
const NAME: usize = 512;

const OPERATORS: [Operator; 20] = [
    Operator::Call,
    Operator::CallPlt,
    Operator::CheriotHi,
    Operator::CheriotLoI,
    Operator::CheriotLoS,
    Operator::CheriotSize,
    Operator::GotPcrelHi,
    Operator::Hi,
    Operator::Lo,
    Operator::PcrelHi,
    Operator::PcrelLo,
    Operator::TlsGdPcrelHi,
    Operator::TlsIePcrelHi,
    Operator::TlsdescAddLo,
    Operator::TlsdescCall,
    Operator::TlsdescHi,
    Operator::TlsdescLoadLo,
    Operator::TprelAdd,
    Operator::TprelHi,
    Operator::TprelLo,
];

fn elf(e: cap_common_elf::error::Error) -> Fault {
    Fault::bare(e.code().as_bytes(), &[b"the object could not be read"])
}

fn window(e: cap_common::window::error::Error) -> Fault {
    Fault::bare(e.code().as_bytes(), &[b"the output could not be written"])
}

struct Line {
    bytes: [u8; LINE],
    length: usize,
}

impl Line {
    fn new() -> Line {
        Line {
            bytes: [0; LINE],
            length: 0,
        }
    }
    fn push(&mut self, b: &[u8]) {
        let n = if self.length + b.len() > LINE {
            LINE - self.length
        } else {
            b.len()
        };
        self.bytes[self.length..self.length + n].copy_from_slice(&b[..n]);
        self.length += n;
    }
    fn number(&mut self, v: i64) {
        let mut d = [0u8; 24];
        let n = number::signed(v, &mut d);
        self.push(&d[..n]);
    }
    fn hex(&mut self, v: u64) {
        let mut d = [0u8; 24];
        let n = number::hex(v, b"0x", &mut d);
        self.push(&d[..n]);
    }
    fn text(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

pub struct Disassembly {
    reader: Reader,
    input: Input,
    symtab: Option<Section>,
    strtab: Option<Section>,
    names: Section,
    symbol_count: u64,
    made: [(u32, u64); MADE],
    made_count: usize,
    rela: [u32; SECTIONS],
}

fn operator_of(kind: RelocationType, name: &[u8]) -> Option<Operator> {
    if kind == RelocationType::Other(Number::CHERIOT_COMPARTMENT_CODE_HI) && name == b"imm20" {
        return Some(Operator::CheriotHi);
    }
    let mut i = 0;
    while i < OPERATORS.len() {
        if super::encoder::operator_kind(OPERATORS[i], name) == Some(kind) {
            return Some(OPERATORS[i]);
        }
        i += 1;
    }
    None
}

fn section_type_name(kind: SectionType) -> Option<&'static [u8]> {
    match kind {
        SectionType::Progbits => Some(b"progbits"),
        SectionType::Nobits => Some(b"nobits"),
        SectionType::InitArray => Some(b"init_array"),
        SectionType::FiniArray => Some(b"fini_array"),
        SectionType::PreinitArray => Some(b"preinit_array"),
        _ => None,
    }
}

fn flag_letters(flags: Flags, out: &mut Line) {
    let letters: [(u64, u8); 8] = [
        (Flags::ALLOC, b'a'),
        (Flags::WRITE, b'w'),
        (Flags::EXECUTE, b'x'),
        (Flags::MERGE, b'M'),
        (Flags::STRINGS, b'S'),
        (Flags::TLS, b'T'),
        (Flags::GROUP, b'G'),
        (Flags::RETAIN, b'R'),
    ];
    let mut i = 0;
    while i < letters.len() {
        if flags.has(letters[i].0) {
            out.push(&[letters[i].1]);
        }
        i += 1;
    }
}

fn plain(name: &[u8]) -> bool {
    if name.is_empty() || name[0] == b'#' || name[0] == b'"' || name[0] == b'%' || name[0] == b':' {
        return false;
    }
    if (name[0] >= b'0' && name[0] <= b'9') || name[0] == b'-' || name[0] == b'+' {
        return false;
    }
    let mut i = 0;
    while i < name.len() {
        let c = name[i];
        if c <= b' '
            || c == b'('
            || c == b')'
            || c == b'['
            || c == b']'
            || c == b'{'
            || c == b'}'
            || c == b';'
            || c == b'"'
            || c >= 0x7f
        {
            return false;
        }
        i += 1;
    }
    true
}

impl Assembler {
    fn put(&mut self, output: &mut Output, line: &Line) -> Result<(), Fault> {
        if let Err(e) = output.write(&mut self.system, line.text()) {
            return Err(window(e));
        }
        if let Err(e) = output.write(&mut self.system, b"\n") {
            return Err(window(e));
        }
        Ok(())
    }

    pub fn disassemble(&mut self, input: Input, output: &mut Output) -> Result<(), Fault> {
        let mut input = input;
        let reader = match Reader::new(&mut self.system, &mut input, 0) {
            Ok(r) => r,
            Err(e) => {
                input.finish();
                return Err(elf(e));
            }
        };
        let header = reader.header();
        let names = match reader.section(&mut self.system, &mut input, header.names) {
            Ok(s) => s,
            Err(e) => {
                input.finish();
                return Err(elf(e));
            }
        };
        let mut d = Disassembly {
            reader,
            input,
            symtab: None,
            strtab: None,
            names,
            symbol_count: 0,
            made: [(0, 0); MADE],
            made_count: 0,
            rela: [0; SECTIONS],
        };
        let r = self.disassemble_with(&mut d, output);
        d.input.finish();
        r
    }

    fn section_at(&mut self, d: &mut Disassembly, i: u32) -> Result<Section, Fault> {
        match d.reader.section(&mut self.system, &mut d.input, i) {
            Ok(s) => Ok(s),
            Err(e) => Err(elf(e)),
        }
    }

    fn symbol_at(&mut self, d: &mut Disassembly, i: u64) -> Result<ElfSymbol, Fault> {
        let symtab = match d.symtab {
            Some(s) => s,
            None => return Err(Fault::bare(b"E002", &[b"the object has no symbol table"])),
        };
        let mut one = [ElfSymbol::new(0, Binding::Local, 0, 0, 0)];
        match d
            .reader
            .symbols(&mut self.system, &mut d.input, &symtab, i, &mut one)
        {
            Ok(1) => Ok(one[0]),
            Ok(_) => Err(Fault::bare(b"E002", &[b"a symbol is missing"])),
            Err(e) => Err(elf(e)),
        }
    }

    fn relocation_at(
        &mut self,
        d: &mut Disassembly,
        rela: &Section,
        i: u64,
    ) -> Result<Relocation, Fault> {
        let mut one = [Relocation::new(0, 0, RelocationType::None, 0)];
        match d
            .reader
            .relocations(&mut self.system, &mut d.input, rela, i, &mut one)
        {
            Ok(1) => Ok(one[0]),
            Ok(_) => Err(Fault::bare(b"E002", &[b"a relocation is missing"])),
            Err(e) => Err(elf(e)),
        }
    }

    fn symbol_name(
        &mut self,
        d: &mut Disassembly,
        s: &ElfSymbol,
        offset: u64,
        out: &mut Line,
    ) -> Result<(), Fault> {
        if s.kind == ElfSymbol::SECTION {
            out.push(b".Ld");
            out.number(s.section as i64);
            out.push(b".");
            out.number(offset as i64);
            return Ok(());
        }
        let strtab = match d.strtab {
            Some(t) => t,
            None => return Err(Fault::bare(b"E002", &[b"the object has no string table"])),
        };
        let mut name = [0u8; NAME];
        let n = match d
            .reader
            .name(&mut self.system, &mut d.input, &strtab, s.name, &mut name)
        {
            Ok(n) => n,
            Err(e) => return Err(elf(e)),
        };
        if plain(&name[..n]) {
            out.push(&name[..n]);
        } else {
            out.push(b"\"");
            out.push(&name[..n]);
            out.push(b"\"");
        }
        Ok(())
    }

    fn disassemble_with(&mut self, d: &mut Disassembly, output: &mut Output) -> Result<(), Fault> {
        let header = d.reader.header();
        let count = header.section_count;
        if count as usize > SECTIONS {
            return Err(Fault::bare(b"R010", &[b"the object has too many sections"]));
        }
        let mut i = 1;
        while i < count {
            let s = self.section_at(d, i)?;
            if s.kind == SectionType::Symtab {
                d.symtab = Some(s);
                d.symbol_count = match s.size.checked_div(s.entry_size) {
                    Some(n) => n,
                    None => 0,
                };
                d.strtab = Some(self.section_at(d, s.link)?);
            }
            if s.kind == SectionType::Rela && (s.info as usize) < SECTIONS {
                d.rela[s.info as usize] = i;
            }
            i += 1;
        }
        i = 1;
        while i < count {
            if d.rela[i as usize] != 0 {
                let rela = self.section_at(d, d.rela[i as usize])?;
                let n = match rela.size.checked_div(rela.entry_size) {
                    Some(n) => n,
                    None => 0,
                };
                let mut k = 0;
                while k < n {
                    let r = self.relocation_at(d, &rela, k)?;
                    if r.symbol != 0
                        && r.kind != RelocationType::Relax
                        && r.kind != RelocationType::Align
                    {
                        let s = self.symbol_at(d, r.symbol as u64)?;
                        if s.kind == ElfSymbol::SECTION {
                            if d.made_count == MADE {
                                return Err(Fault::bare(
                                    b"R010",
                                    &[b"too many section-relative references"],
                                ));
                            }
                            d.made[d.made_count] = (s.section, r.addend as u64);
                            d.made_count += 1;
                        }
                    }
                    k += 1;
                }
            }
            i += 1;
        }
        let mut k = 1;
        while k < d.symbol_count {
            let s = self.symbol_at(d, k)?;
            if s.section == ElfSymbol::ABSOLUTE && s.kind != ElfSymbol::FILE {
                let mut line = Line::new();
                self.binding(d, &s, output)?;
                line.push(b"(.set ");
                self.symbol_name(d, &s, 0, &mut line)?;
                line.push(b" ");
                line.number(s.value as i64);
                line.push(b")");
                self.put(output, &line)?;
            }
            k += 1;
        }
        i = 1;
        while i < count {
            let s = self.section_at(d, i)?;
            if let Some(kind) = section_type_name(s.kind) {
                self.write_section(d, i, &s, kind, output)?;
            }
            i += 1;
        }
        Ok(())
    }

    fn binding(
        &mut self,
        d: &mut Disassembly,
        s: &ElfSymbol,
        output: &mut Output,
    ) -> Result<(), Fault> {
        let mut line = Line::new();
        let word: &[u8] = match s.binding {
            Binding::Global => b"(.globl ",
            Binding::Weak => b"(.weak ",
            _ => b"",
        };
        if !word.is_empty() {
            line.push(word);
            self.symbol_name(d, s, 0, &mut line)?;
            line.push(b")");
            self.put(output, &line)?;
        }
        let kind: &[u8] = match s.kind {
            ElfSymbol::FUNCTION => b"function",
            ElfSymbol::OBJECT => b"object",
            ElfSymbol::TLS => b"tls_object",
            _ => b"",
        };
        if !kind.is_empty() {
            line = Line::new();
            line.push(b"(.type ");
            self.symbol_name(d, s, 0, &mut line)?;
            line.push(b" ");
            line.push(kind);
            line.push(b")");
            self.put(output, &line)?;
        }
        if s.size != 0 {
            line = Line::new();
            line.push(b"(.size ");
            self.symbol_name(d, s, 0, &mut line)?;
            line.push(b" ");
            line.number(s.size as i64);
            line.push(b")");
            self.put(output, &line)?;
        }
        if s.visibility & 0x80 != 0 {
            line = Line::new();
            line.push(b"(.variant-cc ");
            self.symbol_name(d, s, 0, &mut line)?;
            line.push(b")");
            self.put(output, &line)?;
        }
        Ok(())
    }

    fn labels(
        &mut self,
        d: &mut Disassembly,
        index: u32,
        offset: u64,
        end: u64,
        output: &mut Output,
    ) -> Result<u64, Fault> {
        let mut next = end;
        let mut k = 1;
        while k < d.symbol_count {
            let s = self.symbol_at(d, k)?;
            let mut skip =
                s.section != index || s.kind == ElfSymbol::SECTION || s.kind == ElfSymbol::FILE;
            if !skip {
                let mut first = Line::new();
                self.symbol_name(d, &s, 0, &mut first)?;
                skip = first.length > 0
                    && (first.bytes[0] == b'$' || (first.length > 1 && first.bytes[1] == b'$'));
            }
            if !skip {
                if s.value == offset {
                    self.binding(d, &s, output)?;
                    let mut line = Line::new();
                    line.push(b"(label ");
                    self.symbol_name(d, &s, 0, &mut line)?;
                    line.push(b")");
                    self.put(output, &line)?;
                } else if s.value > offset && s.value < next {
                    next = s.value;
                }
            }
            k += 1;
        }
        let mut m = 0;
        let mut written = false;
        while m < d.made_count {
            let (sec, at) = d.made[m];
            if sec == index {
                if at == offset && !written {
                    let mut line = Line::new();
                    line.push(b"(label .Ld");
                    line.number(index as i64);
                    line.push(b".");
                    line.number(offset as i64);
                    line.push(b")");
                    self.put(output, &line)?;
                    written = true;
                } else if at > offset && at < next {
                    next = at;
                }
            }
            m += 1;
        }
        Ok(next)
    }

    fn write_section(
        &mut self,
        d: &mut Disassembly,
        index: u32,
        s: &Section,
        kind: &[u8],
        output: &mut Output,
    ) -> Result<(), Fault> {
        let mut line = Line::new();
        line.push(b"(.section \"");
        let mut name = [0u8; NAME];
        let n = match d
            .reader
            .name(&mut self.system, &mut d.input, &d.names, s.name, &mut name)
        {
            Ok(n) => n,
            Err(e) => return Err(elf(e)),
        };
        line.push(&name[..n]);
        line.push(b"\" {:flags \"");
        flag_letters(s.flags, &mut line);
        line.push(b"\" :type \"");
        line.push(kind);
        line.push(b"\"})");
        self.put(output, &line)?;
        if s.align > 1 {
            let mut p = 0;
            while (1u64 << p) < s.align {
                p += 1;
            }
            line = Line::new();
            line.push(b"(.p2align ");
            line.number(p);
            line.push(b")");
            self.put(output, &line)?;
        }
        let rela = if d.rela[index as usize] != 0 {
            Some(self.section_at(d, d.rela[index as usize])?)
        } else {
            None
        };
        let relocations = match &rela {
            Some(r) if r.entry_size > 0 => r.size / r.entry_size,
            _ => 0,
        };
        let mut cursor = 0u64;
        let mut offset = 0u64;
        let code = s.flags.has(Flags::EXECUTE);
        while offset < s.size || offset == 0 {
            let next = self.labels(d, index, offset, s.size, output)?;
            if offset >= s.size {
                break;
            }
            if s.kind == SectionType::Nobits {
                line = Line::new();
                line.push(b"(.zero ");
                line.number((next - offset) as i64);
                line.push(b")");
                self.put(output, &line)?;
                offset = next;
                continue;
            }
            while offset < next {
                let mut here = [Relocation::new(0, 0, RelocationType::None, 0); 4];
                let mut count = 0;
                while let Some(r) = &rela {
                    if cursor >= relocations {
                        break;
                    }
                    let x = self.relocation_at(d, r, cursor)?;
                    if x.offset < offset {
                        cursor += 1;
                        continue;
                    }
                    if x.offset != offset {
                        break;
                    }
                    if x.kind != RelocationType::Relax && count < 4 {
                        here[count] = x;
                        count += 1;
                    }
                    cursor += 1;
                }
                let mut limit = next;
                if let Some(r) = &rela
                    && cursor < relocations
                {
                    let x = self.relocation_at(d, r, cursor)?;
                    if x.offset > offset && x.offset < limit {
                        limit = x.offset;
                    }
                }
                let step = if code {
                    self.write_instruction(d, s, offset, next, &here[..count], output)?
                } else {
                    self.write_data(d, s, offset, limit, &here[..count], output)?
                };
                offset += step;
            }
        }
        if s.size > 0 {
            self.labels(d, index, s.size, s.size, output)?;
        }
        Ok(())
    }

    fn read_bytes(
        &mut self,
        d: &mut Disassembly,
        s: &Section,
        offset: u64,
        n: usize,
    ) -> Result<u64, Fault> {
        let mut b = [0u8; 8];
        if let Err(e) = d.reader.bytes(
            &mut self.system,
            &mut d.input,
            s.offset + offset,
            &mut b[..n],
        ) {
            return Err(elf(e));
        }
        let mut v = 0u64;
        let mut i = 0;
        while i < n {
            v |= (b[i] as u64) << (8 * i);
            i += 1;
        }
        Ok(v)
    }

    fn reference(
        &mut self,
        d: &mut Disassembly,
        r: &Relocation,
        line: &mut Line,
    ) -> Result<(), Fault> {
        let s = self.symbol_at(d, r.symbol as u64)?;
        if s.kind == ElfSymbol::SECTION {
            self.symbol_name(d, &s, r.addend as u64, line)?;
            return Ok(());
        }
        if r.addend != 0 {
            line.push(b"(+ ");
            self.symbol_name(d, &s, 0, line)?;
            line.push(b" ");
            line.number(r.addend);
            line.push(b")");
        } else {
            self.symbol_name(d, &s, 0, line)?;
        }
        Ok(())
    }

    fn write_data(
        &mut self,
        d: &mut Disassembly,
        s: &Section,
        offset: u64,
        next: u64,
        here: &[Relocation],
        output: &mut Output,
    ) -> Result<u64, Fault> {
        let mut line = Line::new();
        let mut i = 0;
        while i < here.len() {
            let ro = here[i].kind == RelocationType::Other(Number::CAP_CAPABILITY_READ_ONLY)
                && i > 0
                && here[i - 1].kind == RelocationType::Vendor;
            if here[i].kind == RelocationType::Other(Number::CHERI_CAPABILITY_Y)
                || here[i].kind == RelocationType::Other(Number::CHERI_CAPABILITY)
                || ro
            {
                line.push(if ro {
                    b"(.capability-ro "
                } else {
                    b"(.capability "
                });
                self.reference(d, &here[i], &mut line)?;
                line.push(b")");
                self.put(output, &line)?;
                return Ok(2 * (self.bits() as u64 / 8));
            }
            i += 1;
        }
        if !here.is_empty() {
            let r = here[0];
            let (width, word): (u64, &[u8]) = match r.kind {
                RelocationType::Word64 | RelocationType::Add64 | RelocationType::Sub64 => {
                    (8, b"(.dword ")
                }
                RelocationType::Word32 | RelocationType::Add32 | RelocationType::Sub32 => {
                    (4, b"(.word ")
                }
                RelocationType::Add16 | RelocationType::Sub16 => (2, b"(.half "),
                RelocationType::Add8 | RelocationType::Sub8 => (1, b"(.byte "),
                _ => (0, b""),
            };
            if width > 0 {
                line.push(word);
                if here.len() >= 2 {
                    line.push(b"(- ");
                    self.reference(d, &here[0], &mut line)?;
                    line.push(b" ");
                    self.reference(d, &here[1], &mut line)?;
                    line.push(b")");
                } else {
                    self.reference(d, &r, &mut line)?;
                }
                line.push(b")");
                self.put(output, &line)?;
                return Ok(width);
            }
        }
        let stop = if next <= offset { offset + 1 } else { next };
        let mut n = 0u64;
        line.push(b"(.byte");
        while offset + n < stop && n < 16 {
            let b = self.read_bytes(d, s, offset + n, 1)?;
            line.push(b" ");
            line.number(b as i64);
            n += 1;
        }
        line.push(b")");
        self.put(output, &line)?;
        Ok(n)
    }

    fn write_instruction(
        &mut self,
        d: &mut Disassembly,
        s: &Section,
        offset: u64,
        next: u64,
        here: &[Relocation],
        output: &mut Output,
    ) -> Result<u64, Fault> {
        let mut line = Line::new();
        let low = self.read_bytes(d, s, offset, 2)? as u32;
        let wide = low & 3 == 3;
        let size = if wide { 4 } else { 2 };
        if offset + size > next || (offset + size > s.size) {
            line.push(b"(.byte ");
            line.number((low & 0xff) as i64);
            line.push(b")");
            self.put(output, &line)?;
            return Ok(1);
        }
        let word = if wide {
            self.read_bytes(d, s, offset, 4)? as u32
        } else {
            low
        };
        let row = match self.set.decode(word, wide) {
            Some(r) => {
                let a = self.alias_for(r, word);
                if a != r && !self.covers(a, here) {
                    r
                } else {
                    a
                }
            }
            None => {
                line.push(if wide { b"(.word " } else { b"(.half " });
                line.hex(word as u64);
                line.push(b")");
                self.put(output, &line)?;
                return Ok(size);
            }
        };
        let long = wide && here.is_empty() && self.compressed && self.compress(word).is_some();
        if long {
            let mut l = Line::new();
            l.push(b"(.option push)");
            self.put(output, &l)?;
            l = Line::new();
            l.push(b"(.option norvc)");
            self.put(output, &l)?;
        }
        self.print_instruction(d, row, word, here, &mut line)?;
        self.put(output, &line)?;
        if long {
            let mut l = Line::new();
            l.push(b"(.option pop)");
            self.put(output, &l)?;
        }
        Ok(size)
    }

    fn covers(&self, r: usize, here: &[Relocation]) -> bool {
        let row = &self.set.rows[r];
        let mut i = 0;
        while i < here.len() {
            if here[i].kind == RelocationType::Vendor {
                i += 1;
                continue;
            }
            let mut found = false;
            let mut k = 0;
            while k < row.operand_count {
                let name = self.set.operands[row.operands[k] as usize].name.get();
                if pc_relative(name) == Some(here[i].kind)
                    || operator_of(here[i].kind, name).is_some()
                {
                    found = true;
                }
                k += 1;
            }
            if !found {
                return false;
            }
            i += 1;
        }
        true
    }

    pub fn alias_for(&self, r: usize, word: u32) -> usize {
        let mut best = r;
        let mut bits = self.set.rows[r].mask.count_ones();
        let mut a = 0;
        while a < self.set.row_count {
            let row = &self.set.rows[a];
            if row.alias
                && row.usable
                && row.decodes_as as usize == r
                && row.matches(word)
                && row.mask.count_ones() > bits
            {
                let order = of(&self.set, a);
                let values = self.values_of(a, &order, word);
                if let Ok(w) = self.place_values(
                    a,
                    &order,
                    &values,
                    cap_common::lisp::position::Position::new(),
                    0,
                ) && w == word
                {
                    best = a;
                    bits = row.mask.count_ones();
                }
            }
            a += 1;
        }
        best
    }

    fn print_instruction(
        &mut self,
        d: &mut Disassembly,
        r: usize,
        word: u32,
        here: &[Relocation],
        line: &mut Line,
    ) -> Result<(), Fault> {
        let order = of(&self.set, r);
        let values = self.values_of(r, &order, word);
        line.push(b"(");
        line.push(self.set.rows[r].name.get());
        let mut last = order.count;
        while last > 0 {
            let slot = order.slots[last - 1];
            if slot.optional && values[last - 1] == slot.default {
                last -= 1;
            } else {
                break;
            }
        }
        let mut k = 0;
        while k < last {
            let slot = order.slots[k];
            let v = values[k];
            if slot.role == Role::Offset {
                line.push(b" ");
                self.print_value(d, r, slot.operand, v, here, line)?;
                line.push(b")");
                k += 1;
                continue;
            }
            line.push(b" ");
            if slot.role == Role::Base {
                line.push(b"(mem ");
            }
            if slot.operand == SP {
                line.push(b"sp");
            } else {
                self.print_value(d, r, slot.operand, v, here, line)?;
            }
            if slot.role == Role::Base
                && (order.no_offset
                    || k + 1 >= order.count
                    || order.slots[k + 1].role != Role::Offset)
            {
                line.push(b")");
            }
            k += 1;
        }
        let mut i = 0;
        while i < here.len() {
            if here[i].kind == RelocationType::TprelAdd {
                let x = here[i];
                let s = self.symbol_at(d, x.symbol as u64)?;
                line.push(b" (%tprel_add ");
                self.symbol_name(d, &s, 0, line)?;
                if x.addend != 0 {
                    line.push(b" ");
                    line.number(x.addend);
                }
                line.push(b")");
            }
            i += 1;
        }
        line.push(b")");
        Ok(())
    }

    fn print_value(
        &mut self,
        d: &mut Disassembly,
        r: usize,
        operand: u16,
        v: i64,
        here: &[Relocation],
        line: &mut Line,
    ) -> Result<(), Fault> {
        let op = self.set.operands[operand as usize];
        let name = op.name.get();
        let class = order::class_in(&self.set, r, operand as usize);
        if class.register() && class != Class::Special {
            let mut t = [0u8; 8];
            let n = registers::name(class, v as u8, &mut t);
            line.push(&t[..n]);
            return Ok(());
        }
        let mut i = 0;
        while i < here.len() {
            let x = here[i];
            if pc_relative(name) == Some(x.kind) {
                self.reference(d, &x, line)?;
                return Ok(());
            }
            if let Some(o) = operator_of(x.kind, name) {
                let s = self.symbol_at(d, x.symbol as u64)?;
                line.push(b"(%");
                line.push(o.name());
                line.push(b" ");
                if s.kind == ElfSymbol::SECTION {
                    self.symbol_name(d, &s, x.addend as u64, line)?;
                } else {
                    self.symbol_name(d, &s, 0, line)?;
                    if x.addend != 0 {
                        line.push(b" ");
                        line.number(x.addend);
                    }
                }
                line.push(b")");
                return Ok(());
            }
            i += 1;
        }
        if pc_relative(name).is_some() {
            if v == 0 {
                line.push(b"(here)");
            } else {
                line.push(b"(+ (here) ");
                line.number(v);
                line.push(b")");
            }
            return Ok(());
        }
        match op.class {
            Class::Csr => {
                match csrs::name(v as u16) {
                    Some(n) => line.push(n),
                    None => line.number(v),
                }
                return Ok(());
            }
            Class::Special => {
                let insn = self.set.rows[r].name.get();
                let mut j = 0;
                while j < self.set.scr_count {
                    let x = &self.set.scrs[j];
                    if x.insn.get() == insn && x.number as i64 == v {
                        line.push(x.name.get());
                        return Ok(());
                    }
                    j += 1;
                }
                line.number(v);
                return Ok(());
            }
            _ => {}
        }
        if (name == b"pred" || name == b"succ") && v != 0 {
            let letters = [(8, b'i'), (4, b'o'), (2, b'r'), (1, b'w')];
            let mut j = 0;
            while j < 4 {
                if v & letters[j].0 != 0 {
                    line.push(&[letters[j].1]);
                }
                j += 1;
            }
            return Ok(());
        }
        if name == b"vm" && v == 0 {
            line.push(b"v0.t");
            return Ok(());
        }
        if (name == b"zimm11" || name == b"zimm10")
            && v >> 8 == 0
            && (v >> 3) & 7 <= 3
            && v & 7 != 4
        {
            let sew: [&[u8]; 4] = [b"e8", b"e16", b"e32", b"e64"];
            let lmul: [&[u8]; 8] = [b"m1", b"m2", b"m4", b"m8", b"", b"mf8", b"mf4", b"mf2"];
            line.push(sew[((v >> 3) & 3) as usize]);
            line.push(b" ");
            line.push(lmul[(v & 7) as usize]);
            line.push(if v & 0x40 != 0 { b" ta" } else { b" tu" });
            line.push(if v & 0x80 != 0 { b" ma" } else { b" mu" });
            return Ok(());
        }
        line.number(v);
        Ok(())
    }
}
