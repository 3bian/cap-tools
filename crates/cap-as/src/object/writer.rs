// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::object::sections::NO_GROUP;
use cap_common::window::output::Output;
use cap_common_elf::binding::Binding;
use cap_common_elf::error::Error;
use cap_common_elf::field::Field;
use cap_common_elf::flags::Flags;
use cap_common_elf::header::Header;
use cap_common_elf::note::Note;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::section::Section;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::strings::Strings;
use cap_common_elf::symbol::Symbol as ElfSymbol;
use cap_common_elf::writer::Writer;

use crate::assembler::Assembler;
use crate::fault::Fault;
use crate::object::sections::SECTIONS;
use crate::object::symbols::{ABSOLUTE, DEFINED, GLOBAL, LOCAL, NAMED, Symbol, VARIANT, WEAK};

const ATTRIBUTES: usize = 1024;

fn elf(e: Error) -> Fault {
    Fault::bare(e.code().as_bytes(), &[b"the object could not be written"])
}

fn list_of(s: &Symbol, dot_l: bool) -> u8 {
    let defined = s.has(DEFINED) && (s.section > 0 || s.has(ABSOLUTE));
    if s.has(GLOBAL | WEAK) {
        return 2;
    }
    if defined {
        if dot_l && !s.has(NAMED) {
            return 0;
        }
        return 1;
    }
    if s.has(NAMED) {
        if s.has(LOCAL) {
            return 1;
        }
        return 2;
    }
    0
}

impl Assembler {
    fn symbol_list(&mut self, id: u32) -> Result<(Symbol, u8), Fault> {
        let s = self.symbol(id)?;
        if s.flags == 0 {
            return Ok((s, 0));
        }
        let mut t = [0u8; 2];
        let n = self.text(id, &mut t);
        let dot_l = n == 2 && t[0] == b'.' && t[1] == b'L';
        Ok((s, list_of(&s, dot_l)))
    }

    fn elf_symbol(&self, s: &Symbol) -> ElfSymbol {
        let binding = if s.has(WEAK) {
            Binding::Weak
        } else if s.has(GLOBAL) || (!s.has(DEFINED) && !s.has(LOCAL)) {
            Binding::Global
        } else {
            Binding::Local
        };
        let section = if s.has(ABSOLUTE) {
            ElfSymbol::ABSOLUTE
        } else if s.has(DEFINED) && s.section > 0 {
            self.sections.list[s.section as usize - 1].index
        } else {
            ElfSymbol::UNDEFINED
        };
        let mut e = ElfSymbol::new(s.string, binding, s.kind, section, s.value);
        if s.sized {
            e.size = s.size;
        }
        if s.has(VARIANT) {
            e.visibility = ElfSymbol::VARIANT_CC;
        }
        e
    }

    pub fn write_object(&mut self, output: &mut Output) -> Result<(), Fault> {
        let bits = self.bits();
        let d = self.directory;
        let dn = self.directory_length;
        let directory = &d[..dn];
        let mut strtab = match Strings::new(&mut self.system, directory, self.pages) {
            Ok(s) => s,
            Err(e) => return Err(elf(e)),
        };
        let mut shstrtab = match Strings::new(&mut self.system, directory, self.pages) {
            Ok(s) => s,
            Err(e) => {
                strtab.finish(&mut self.system);
                return Err(elf(e));
            }
        };
        let r = self.write_with(output, &mut strtab, &mut shstrtab, bits);
        strtab.finish(&mut self.system);
        shstrtab.finish(&mut self.system);
        r
    }

    fn write_with(
        &mut self,
        output: &mut Output,
        strtab: &mut Strings,
        shstrtab: &mut Strings,
        bits: u32,
    ) -> Result<(), Fault> {
        let mut index = 1u32;
        let mut mains = 0u32;
        let mut i = 0;
        while i < self.sections.count {
            if self.sections.list[i].parent == i {
                if self.sections.list[i].group != NO_GROUP && self.first_in_group(i) {
                    self.sections.list[i].group_index = index;
                    index += 1;
                }
                self.sections.list[i].index = index;
                index += 1;
                mains += 1;
                self.sections.list[i].symbol = mains;
                if self.relocations_of(i) > 0 {
                    self.sections.list[i].rela = index;
                    index += 1;
                } else {
                    self.sections.list[i].rela = 0;
                }
            }
            i += 1;
        }
        i = 0;
        while i < self.sections.count {
            let p = self.sections.list[i].parent;
            if p != i {
                self.sections.list[i].index = self.sections.list[p].index;
                self.sections.list[i].symbol = self.sections.list[p].symbol;
                self.sections.list[i].rela = self.sections.list[p].rela;
            }
            i += 1;
        }
        let note_index = index;
        let attributes_index = index + 1;
        let symtab_index = index + 2;
        let strtab_index = index + 3;
        let shstrtab_index = index + 4;
        let mut next = 1 + mains;
        let mut pass = 1u8;
        while pass <= 2 {
            let mut id = 0u32;
            while (id as u64) < self.symbols.length() {
                let (mut s, list) = self.symbol_list(id)?;
                if list == pass {
                    s.index = next;
                    next += 1;
                    let mut t = [0u8; 4096];
                    let n = self.text(id, &mut t);
                    s.string = match strtab.add(&mut self.system, &t[..n]) {
                        Ok(o) => o,
                        Err(e) => return Err(elf(e)),
                    };
                    self.set_symbol(id, &s)?;
                }
                id += 1;
            }
            pass += 1;
        }
        let mut locals = 1 + mains;
        let mut id = 0u32;
        while (id as u64) < self.symbols.length() {
            let (_, list) = self.symbol_list(id)?;
            if list == 1 {
                locals += 1;
            }
            id += 1;
        }
        let symbol_count = next;
        let mut names = [0u32; 2 * crate::object::sections::SECTIONS];
        i = 0;
        while i < self.sections.count {
            if self.sections.list[i].parent != i {
                i += 1;
                continue;
            }
            let mut n = [0u8; 80];
            let len = self.sections.list[i].name_length;
            n[..len].copy_from_slice(self.sections.list[i].name());
            names[2 * i] = add(self, shstrtab, &n[..len])?;
            if self.sections.list[i].rela != 0 {
                let mut r = [0u8; 80];
                r[..5].copy_from_slice(b".rela");
                r[5..5 + len].copy_from_slice(&n[..len]);
                names[2 * i + 1] = add(self, shstrtab, &r[..5 + len])?;
            }
            i += 1;
        }
        let group_name = add(self, shstrtab, b".group")?;
        let note_name = add(self, shstrtab, Note::SECTION)?;
        let attributes_name = add(self, shstrtab, b".riscv.attributes")?;
        let symtab_name = add(self, shstrtab, b".symtab")?;
        let strtab_name = add(self, shstrtab, b".strtab")?;
        let shstrtab_name = add(self, shstrtab, b".shstrtab")?;
        let note = match Note::target(&self.target) {
            Ok(n) => n,
            Err(e) => return Err(elf(e)),
        };
        let mut header = Header::new(bits, Header::RELOCATABLE);
        header.flags = Header::target_flags(&self.target);
        header.names = shstrtab_index;
        header.section_count = shstrtab_index + 1;
        let d = self.directory;
        let dn = self.directory_length;
        let mut writer = match Writer::new(&mut self.system, &d[..dn], self.pages, header) {
            Ok(w) => w,
            Err(e) => return Err(elf(e)),
        };
        let r = self.write_sections(
            output,
            &mut writer,
            &names,
            strtab,
            shstrtab,
            [
                note_name as u64,
                symtab_name as u64,
                strtab_name as u64,
                shstrtab_name as u64,
                symtab_index as u64,
                strtab_index as u64,
                locals as u64,
                symbol_count as u64,
                note_index as u64,
                attributes_name as u64,
                attributes_index as u64,
                group_name as u64,
            ],
            &note,
        );
        writer.discard(&mut self.system);
        r
    }

    #[allow(clippy::too_many_arguments)]
    fn write_sections(
        &mut self,
        output: &mut Output,
        writer: &mut Writer,
        names: &[u32],
        strtab: &mut Strings,
        shstrtab: &mut Strings,
        n: [u64; 12],
        note: &Note,
    ) -> Result<(), Fault> {
        let bits = self.bits();
        let word = if bits == 64 { 8 } else { 4 };
        let [
            note_name,
            symtab_name,
            strtab_name,
            shstrtab_name,
            symtab_index,
            strtab_index,
            locals,
            symbol_count,
            _,
            attributes_name,
            attributes_index,
            group_name,
        ] = n;
        let mut attributes = [0u8; ATTRIBUTES];
        let attributes_length = riscv_attributes(&self.target, &mut attributes);
        let mut i = 0;
        while i < self.sections.count {
            if self.sections.list[i].parent != i {
                i += 1;
                continue;
            }
            let all = self.relocations_of(i);
            let group = self.sections.list[i].group;
            if group != NO_GROUP && self.first_in_group(i) {
                let mut members = 0u64;
                let mut j = i;
                while j < self.sections.count {
                    if self.sections.list[j].parent == j && self.sections.list[j].group == group {
                        members += 1;
                        if self.sections.list[j].rela != 0 {
                            members += 1;
                        }
                    }
                    j += 1;
                }
                let signature = self.symbol(group)?.index;
                let mut g = Section::new(
                    group_name as u32,
                    SectionType::Group,
                    Flags::new(0),
                    4 * (1 + members),
                    4,
                );
                g.entry_size = 4;
                g.link = symtab_index as u32;
                g.info = signature;
                if let Err(e) = writer.section(&mut self.system, &g) {
                    return Err(elf(e));
                }
            }
            let s = &self.sections.list[i];
            let size = s.total;
            let section = Section::new(names[2 * i], s.kind, s.flags, size, s.align);
            if let Err(e) = writer.section(&mut self.system, &section) {
                return Err(elf(e));
            }
            if s.rela != 0 {
                let count = all;
                let grouped = if group != NO_GROUP { Flags::GROUP } else { 0 };
                let mut rela = Section::new(
                    names[2 * i + 1],
                    SectionType::Rela,
                    Flags::new(Flags::INFO_LINK | grouped),
                    count * Relocation::size(bits) as u64,
                    word,
                );
                rela.entry_size = Relocation::size(bits) as u64;
                rela.link = symtab_index as u32;
                rela.info = s.index;
                if let Err(e) = writer.section(&mut self.system, &rela) {
                    return Err(elf(e));
                }
            }
            i += 1;
        }
        let mut sections = [
            Section::new(
                note_name as u32,
                SectionType::Note,
                Flags::new(0),
                note.size() as u64,
                4,
            ),
            Section::new(
                attributes_name as u32,
                SectionType::RiscvAttributes,
                Flags::new(0),
                attributes_length as u64,
                1,
            ),
            Section::new(
                symtab_name as u32,
                SectionType::Symtab,
                Flags::new(0),
                symbol_count * ElfSymbol::size(bits) as u64,
                word,
            ),
            Section::new(
                strtab_name as u32,
                SectionType::Strtab,
                Flags::new(0),
                strtab.length(),
                1,
            ),
            Section::new(
                shstrtab_name as u32,
                SectionType::Strtab,
                Flags::new(0),
                shstrtab.length(),
                1,
            ),
        ];
        sections[2].entry_size = ElfSymbol::size(bits) as u64;
        sections[2].link = strtab_index as u32;
        sections[2].info = locals as u32;
        let mut k = 0;
        while k < 5 {
            if let Err(e) = writer.section(&mut self.system, &sections[k]) {
                return Err(elf(e));
            }
            k += 1;
        }
        if let Err(e) = writer.header(&mut self.system, output) {
            return Err(elf(e));
        }
        i = 0;
        while i < self.sections.count {
            if self.sections.list[i].parent != i {
                i += 1;
                continue;
            }
            self.write_group(output, writer, i)?;
            let mut order = [0usize; SECTIONS];
            let parts = self.children(i, &mut order);
            let index = self.sections.list[i].index;
            if self.sections.list[i].kind != SectionType::Nobits && self.sections.list[i].total > 0
            {
                if let Err(e) = writer.start(&mut self.system, output, index) {
                    return Err(elf(e));
                }
                let mut written = 0u64;
                let mut k = 0;
                while k < parts {
                    let c = order[k];
                    let zeros = [0u8; 64];
                    while written < self.sections.list[c].base {
                        let gap = self.sections.list[c].base - written;
                        let z = if gap > 64 { 64 } else { gap as usize };
                        if let Err(e) = writer.bytes(&mut self.system, output, &zeros[..z]) {
                            return Err(elf(e));
                        }
                        written += z as u64;
                    }
                    let length = match &self.sections.list[c].bytes {
                        Some(b) => b.length(),
                        None => 0,
                    };
                    let mut at = 0u64;
                    let mut chunk = [0u8; 4096];
                    while at < length {
                        let got = match &mut self.sections.list[c].bytes {
                            Some(b) => match b.copy(&mut self.system, at, &mut chunk) {
                                Ok(n) => n,
                                Err(_) => 0,
                            },
                            None => 0,
                        };
                        if got == 0 {
                            return Err(Fault::bare(b"C006", &[b"section bytes were lost"]));
                        }
                        if let Err(e) = writer.bytes(&mut self.system, output, &chunk[..got]) {
                            return Err(elf(e));
                        }
                        at += got as u64;
                    }
                    written += length;
                    k += 1;
                }
            }
            let rela = self.sections.list[i].rela;
            if rela != 0 {
                if let Err(e) = writer.start(&mut self.system, output, rela) {
                    return Err(elf(e));
                }
                let mut batch = [Relocation::new(
                    0,
                    0,
                    cap_common_elf::relocation_type::RelocationType::None,
                    0,
                ); 16];
                let mut filled = 0;
                let mut k = 0;
                while k < parts {
                    let c = order[k];
                    let count = self.sections.list[c].relocation_count();
                    let mut n = 0u64;
                    while n < count {
                        let rec = self.sections.relocation(&mut self.system, c, n)?;
                        let symbol = if rec.section {
                            self.sections.list[rec.target as usize].symbol
                        } else if rec.kind == cap_common_elf::relocation_type::RelocationType::Relax
                        {
                            0
                        } else {
                            self.symbol(rec.target)?.index
                        };
                        batch[filled] = Relocation::new(rec.offset, symbol, rec.kind, rec.addend);
                        filled += 1;
                        if filled == 16 {
                            if let Err(e) = writer.relocations(&mut self.system, output, &batch) {
                                return Err(elf(e));
                            }
                            filled = 0;
                        }
                        n += 1;
                    }
                    k += 1;
                }
                if let Err(e) = writer.relocations(&mut self.system, output, &batch[..filled]) {
                    return Err(elf(e));
                }
            }
            i += 1;
        }
        let ni = n[8] as u32;
        if let Err(e) = writer.start(&mut self.system, output, ni) {
            return Err(elf(e));
        }
        if let Err(e) = writer.note(&mut self.system, output, note) {
            return Err(elf(e));
        }
        if let Err(e) = writer.start(&mut self.system, output, attributes_index as u32) {
            return Err(elf(e));
        }
        if let Err(e) = writer.bytes(&mut self.system, output, &attributes[..attributes_length]) {
            return Err(elf(e));
        }
        if let Err(e) = writer.start(&mut self.system, output, symtab_index as u32) {
            return Err(elf(e));
        }
        let mut batch = [ElfSymbol::new(0, Binding::Local, 0, 0, 0); 16];
        let mut filled = 1;
        i = 0;
        while i < self.sections.count {
            if self.sections.list[i].parent != i {
                i += 1;
                continue;
            }
            batch[filled] = ElfSymbol::new(
                0,
                Binding::Local,
                ElfSymbol::SECTION,
                self.sections.list[i].index,
                0,
            );
            filled += 1;
            if filled == 16 {
                if let Err(e) = writer.symbols(&mut self.system, output, &batch) {
                    return Err(elf(e));
                }
                filled = 0;
            }
            i += 1;
        }
        let mut pass = 1u8;
        while pass <= 2 {
            let mut id = 0u32;
            while (id as u64) < self.symbols.length() {
                let (s, list) = self.symbol_list(id)?;
                if list == pass {
                    batch[filled] = self.elf_symbol(&s);
                    filled += 1;
                    if filled == 16 {
                        if let Err(e) = writer.symbols(&mut self.system, output, &batch) {
                            return Err(elf(e));
                        }
                        filled = 0;
                    }
                }
                id += 1;
            }
            pass += 1;
        }
        if let Err(e) = writer.symbols(&mut self.system, output, &batch[..filled]) {
            return Err(elf(e));
        }
        if let Err(e) = writer.start(&mut self.system, output, strtab_index as u32) {
            return Err(elf(e));
        }
        if let Err(e) = writer.strings(&mut self.system, output, strtab) {
            return Err(elf(e));
        }
        if let Err(e) = writer.start(&mut self.system, output, strtab_index as u32 + 1) {
            return Err(elf(e));
        }
        if let Err(e) = writer.strings(&mut self.system, output, shstrtab) {
            return Err(elf(e));
        }
        if let Err(e) = writer.finish(&mut self.system, output) {
            return Err(elf(e));
        }
        Ok(())
    }
}

impl Assembler {
    fn first_in_group(&self, i: usize) -> bool {
        let group = self.sections.list[i].group;
        let mut j = 0;
        while j < i {
            if self.sections.list[j].parent == j && self.sections.list[j].group == group {
                return false;
            }
            j += 1;
        }
        true
    }

    fn write_group(
        &mut self,
        output: &mut Output,
        writer: &mut Writer,
        i: usize,
    ) -> Result<(), Fault> {
        let group = self.sections.list[i].group;
        if group == NO_GROUP || !self.first_in_group(i) {
            return Ok(());
        }
        let at = self.sections.list[i].group_index;
        let first: u32 = if self.sections.list[i].comdat { 1 } else { 0 };
        if let Err(e) = writer.start(&mut self.system, output, at) {
            return Err(elf(e));
        }
        if let Err(e) = writer.bytes(&mut self.system, output, &first.to_le_bytes()) {
            return Err(elf(e));
        }
        let mut j = i;
        while j < self.sections.count {
            if self.sections.list[j].parent == j && self.sections.list[j].group == group {
                let idx = self.sections.list[j].index;
                let rela = self.sections.list[j].rela;
                if let Err(e) = writer.bytes(&mut self.system, output, &idx.to_le_bytes()) {
                    return Err(elf(e));
                }
                if rela != 0
                    && let Err(e) = writer.bytes(&mut self.system, output, &rela.to_le_bytes())
                {
                    return Err(elf(e));
                }
            }
            j += 1;
        }
        Ok(())
    }

    fn relocations_of(&self, i: usize) -> u64 {
        let mut n = 0;
        let mut k = 0;
        while k < self.sections.count {
            if self.sections.list[k].parent == i {
                n += self.sections.list[k].relocation_count();
            }
            k += 1;
        }
        n
    }

    fn children(&self, i: usize, out: &mut [usize; SECTIONS]) -> usize {
        let mut n = 0;
        let mut last: Option<(u64, i64)> = None;
        loop {
            let mut best: Option<usize> = None;
            let mut k = 0;
            while k < self.sections.count {
                let e = &self.sections.list[k];
                let key = (e.base, e.sub);
                let after = match last {
                    Some(l) => key > l,
                    None => true,
                };
                if e.parent == i && after {
                    let better = match best {
                        Some(b) => key < (self.sections.list[b].base, self.sections.list[b].sub),
                        None => true,
                    };
                    if better {
                        best = Some(k);
                    }
                }
                k += 1;
            }
            match best {
                Some(b) => {
                    out[n] = b;
                    n += 1;
                    last = Some((self.sections.list[b].base, self.sections.list[b].sub));
                }
                None => return n,
            }
        }
    }
}

fn add(a: &mut Assembler, strings: &mut Strings, name: &[u8]) -> Result<u32, Fault> {
    match strings.add(&mut a.system, name) {
        Ok(o) => Ok(o),
        Err(e) => Err(elf(e)),
    }
}

fn put(bytes: &[u8], arch: &mut [u8; 768], a: &mut usize) {
    let k = bytes.len().min(arch.len() - *a);
    arch[*a..*a + k].copy_from_slice(&bytes[..k]);
    *a += k;
}

fn version_of(name: &[u8]) -> &'static [u8] {
    match name {
        b"i" | b"a" => b"2p1",
        b"f" | b"d" | b"q" => b"2p2",
        b"e" | b"m" | b"c" | b"zicsr" | b"zifencei" => b"2p0",
        b"y" => b"0p9",
        _ => b"1p0",
    }
}

pub fn riscv_attributes(
    target: &cap_common::target::target::Target,
    out: &mut [u8; ATTRIBUTES],
) -> usize {
    let mut isa = [0u8; 512];
    let n = target.isa.isa_string(&mut isa);
    let isa = &isa[..n];
    let mut arch = [0u8; 768];
    let mut a = 0;
    put(&isa[..4], &mut arch, &mut a);
    put(&isa[4..5], &mut arch, &mut a);
    put(version_of(&isa[4..5]), &mut arch, &mut a);
    let mut i = 5;
    while i < n && isa[i] != b'_' {
        put(b"_", &mut arch, &mut a);
        put(&isa[i..i + 1], &mut arch, &mut a);
        put(version_of(&isa[i..i + 1]), &mut arch, &mut a);
        i += 1;
    }
    while i < n {
        let start = i + 1;
        let mut end = start;
        while end < n && isa[end] != b'_' {
            end += 1;
        }
        if end > start {
            put(b"_", &mut arch, &mut a);
            put(&isa[start..end], &mut arch, &mut a);
            put(version_of(&isa[start..end]), &mut arch, &mut a);
        }
        i = end;
    }
    let e = isa[4] == b'e';
    let mut body = [0u8; 800];
    let mut b = 0;
    body[b] = 4;
    body[b + 1] = if e { 4 } else { 16 };
    b += 2;
    body[b] = 5;
    b += 1;
    let k = a.min(body.len() - b - 1);
    body[b..b + k].copy_from_slice(&arch[..k]);
    b += k;
    body[b] = 0;
    b += 1;
    let file_length = (1 + 4 + b) as u32;
    let sub_length = 4 + 6 + file_length;
    let mut o = 0;
    out[o] = b'A';
    o += 1;
    Field::put32(out, o, sub_length);
    o += 4;
    out[o..o + 6].copy_from_slice(b"riscv\0");
    o += 6;
    out[o] = 1;
    o += 1;
    Field::put32(out, o, file_length);
    o += 4;
    out[o..o + b].copy_from_slice(&body[..b]);
    o + b
}
