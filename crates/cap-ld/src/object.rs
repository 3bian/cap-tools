// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::words::append;
use cap_common_elf::binding::Binding;
use cap_common_elf::field::Field;
use cap_common_elf::flags::Flags;
use cap_common_elf::header::Header;
use cap_common_elf::note::Note;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::symbol::Symbol;
use crate::image::Image;
use crate::linker::{Linker, NAME, NONE, Stop};
use crate::part::{DISCARDED, Part, SPECIAL};
use crate::symbols::{ABSOLUTE, COMMON, Global, IN_SECTION, STRONG_REF, UNDEFINED, WEAK_REF};

const ABI_FLAGS: u32 = Header::FLOAT_QUAD
    | Header::RVE
    | Header::CHERIABI
    | Header::CAP_MODE
    | Header::CHERIOT
    | cap_common_riscv::flavour::EF_RISCV_RVY_V1_0;

pub const CAPABILITIES: usize = 96;
const GROUP_MEMBERS: usize = 64;
pub const OBJECT: usize = 96;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Object {
    pub file: u32,
    pub bits: u32,
    pub member: u8,
    pub base: u64,
    pub header: u64,
    pub flags: u32,
    pub section_count: u32,
    pub symtab: u32,
    pub strtab: u32,
    pub symbol_count: u32,
    pub locals: u32,
    pub names: u32,
    pub parts: u64,
    pub map: u64,
    pub name: u64,
    pub name_length: u32,
    pub out_first: u32,
    pub out_count: u32,
    pub archive_file: u32,
}

impl Linker {
    pub fn allows_undefined(&self) -> bool {
        self.options.image == Image::Relocatable || self.options.image == Image::Shared
    }

    fn copied(&self, kind: &SectionType, flags: u64) -> bool {
        if flags & Flags::EXCLUDE != 0 {
            return false;
        }
        match kind {
            SectionType::Null
            | SectionType::Symtab
            | SectionType::Strtab
            | SectionType::Rela
            | SectionType::Hash
            | SectionType::Dynamic
            | SectionType::Rel
            | SectionType::Dynsym
            | SectionType::Group
            | SectionType::SymtabShndx => false,
            _ => true,
        }
    }

    fn drop_repeated_groups(
        &mut self,
        o: &Object,
        reader: &cap_common_elf::reader::Reader,
    ) -> Result<(), Stop> {
        if o.symtab == 0 {
            return Ok(());
        }
        let mut i = 1;
        while i < o.section_count {
            let p = self.part(o.parts as u32 + i)?;
            i += 1;
            if p.kind != SectionType::Group.number() || p.size < 4 {
                continue;
            }
            let mut words = [0u8; 4 * GROUP_MEMBERS];
            let size = if p.size as usize > words.len() {
                words.len()
            } else {
                p.size as usize
            };
            self.elf_bytes(o, reader, p.offset, &mut words[..size])?;
            if words[0] & 1 == 0 {
                continue;
            }
            let table = self.elf_section(o, reader, o.symtab)?;
            let strings = self.elf_section(o, reader, o.strtab)?;
            let mut one = [Symbol::new(0, Binding::Local, 0, 0, 0); 1];
            if self.elf_symbols(o, reader, &table, p.info as u64, &mut one)? == 0 {
                continue;
            }
            let mut name = [0u8; NAME];
            let mut n = self.elf_name(o, reader, &strings, one[0].name, &mut name)?;
            if n == 0 && one[0].kind == Symbol::SECTION {
                let names = self.elf_section(o, reader, o.names)?;
                let s = self.elf_section(o, reader, one[0].section)?;
                n = self.elf_name(o, reader, &names, s.name, &mut name)?;
            }
            let found = match self.comdats.find(&mut self.system, &name[..n]) {
                Ok(f) => f.is_some(),
                Err(_) => return Err(self.window()),
            };
            if !found {
                let dir = self.dir();
                if self
                    .comdats
                    .add(&mut self.system, &dir[..self.directory_length], &name[..n])
                    .is_err()
                {
                    return Err(self.window());
                }
                continue;
            }
            let mut w = 4;
            while w + 4 <= size {
                let member =
                    u32::from_le_bytes([words[w], words[w + 1], words[w + 2], words[w + 3]]);
                w += 4;
                if member > 0 && member < o.section_count {
                    let mut m = self.part(o.parts as u32 + member)?;
                    m.state |= SPECIAL | DISCARDED;
                    self.set_part(o.parts as u32 + member, &m)?;
                }
            }
        }
        Ok(())
    }

    fn duplicate(&mut self, id: u32, g: &Global, o: &Object) -> Result<(), Stop> {
        let mut name = [0u8; NAME];
        let n = self.symbols.name(&mut self.system, id, &mut name);
        let first = self.object(g.object)?;
        let mut a = [0u8; NAME];
        let a_length = self.object_name(&first, &mut a);
        let mut b = [0u8; NAME];
        let b_length = self.object_name(o, &mut b);
        self.error(
            b"K002",
            &[
                b"`",
                &name[..n],
                b"` in ",
                &a[..a_length],
                b" and ",
                &b[..b_length],
            ],
        );
        Ok(())
    }

    pub fn read_object(
        &mut self,
        file: u32,
        base: u64,
        header: u64,
        member: &[u8],
    ) -> Result<u32, Stop> {
        let mut o = Object::new(file, base, header);
        if header != 0 {
            o.name = match self.texts.add(&mut self.system, member) {
                Ok(at) => at,
                Err(_) => return Err(self.window()),
            };
            o.name_length = member.len() as u32;
        }
        let reader = self.reader(&o)?;
        let h = reader.header();
        let mut name = [0u8; NAME];
        let name_length = self.object_name(&o, &mut name);
        if h.machine == Header::RISCV && h.kind == Header::SHARED && header == 0 {
            o.bits = h.bits;
            o.flags = h.flags;
            self.read_shared(&o, &reader, &name[..name_length])?;
            return Ok(NONE);
        }
        if h.machine != Header::RISCV || h.kind != Header::RELOCATABLE {
            return Err(self.error(
                b"C006",
                &[&name[..name_length], b": not a RISC-V relocatable object"],
            ));
        }
        o.bits = h.bits;
        o.flags = h.flags;
        o.section_count = h.section_count;
        o.names = h.names;
        o.parts = self.parts.length();
        let index = self.objects.length() as u32;
        let mut note = [0u8; CAPABILITIES];
        let mut note_length = default_flavour(o.flags, &mut note);
        let mut i = 0;
        while i < o.section_count {
            let s = self.elf_section(&o, &reader, i)?;
            let mut p = Part::new(index);
            p.kind = s.kind.number();
            p.flags = s.flags.bits;
            p.size = s.size;
            p.align = if s.align == 0 { 1 } else { s.align };
            p.offset = s.offset;
            p.name = s.name;
            p.info = s.info;
            p.link = s.link;
            if i == 0 || !self.copied(&s.kind, s.flags.bits) {
                p.state |= SPECIAL;
            }
            if s.kind == SectionType::Symtab {
                o.symtab = i;
                o.strtab = s.link;
                o.symbol_count = (s.size / Symbol::size(o.bits) as u64) as u32;
                o.locals = s.info;
            }
            if s.kind == SectionType::Note {
                let names = self.elf_section(&o, &reader, o.names)?;
                let mut text = [0u8; NAME];
                let n = self.elf_name(&o, &reader, &names, s.name, &mut text)?;
                if &text[..n] == Note::SECTION {
                    self.open_file(o.file)?;
                    let result = match self.input.as_mut() {
                        Some(input) => reader.note(&mut self.system, input, &s, 0),
                        None => return Err(self.window()),
                    };
                    match result {
                        Ok(record) if record.is_target() => {
                            note_length = flavour(record.description(), &mut note);
                        }
                        Ok(_) => {}
                        Err(e) => return Err(self.bad_object(&o, e)),
                    }
                }
            }
            self.add_part(&p)?;
            i += 1;
        }
        self.drop_repeated_groups(&o, &reader)?;
        i = 1;
        while i < o.section_count {
            let p = self.part(o.parts as u32 + i)?;
            if p.kind == SectionType::Rela.number() && p.info != 0 && p.info < o.section_count {
                let mut target = self.part(o.parts as u32 + p.info)?;
                target.rela = i;
                self.set_part(o.parts as u32 + p.info, &target)?;
            }
            i += 1;
        }
        if self.first == NONE {
            self.first = index;
            self.bits = o.bits;
            self.flags = o.flags;
            self.cheri = note;
            self.cheri_length = note_length;
        } else if o.bits != self.bits
            || (o.flags & ABI_FLAGS) != (self.flags & ABI_FLAGS)
            || note[..note_length] != self.cheri[..self.cheri_length]
        {
            let first = self.object(self.first)?;
            let mut first_name = [0u8; NAME];
            let first_length = self.object_name(&first, &mut first_name);
            let mut a = [0u8; 160];
            let cheri = self.cheri;
            let a_length = describe(self.bits, self.flags, &cheri[..self.cheri_length], &mut a);
            let mut b = [0u8; 160];
            let b_length = describe(o.bits, o.flags, &note[..note_length], &mut b);
            return Err(self.error(
                b"K004",
                &[
                    &first_name[..first_length],
                    b" (",
                    &a[..a_length],
                    b") and ",
                    &name[..name_length],
                    b" (",
                    &b[..b_length],
                    b")",
                ],
            ));
        }
        o.map = self.map.length();
        let mut b = [0u8; crate::object::OBJECT];
        o.write(&mut b);
        if self.objects.add(&mut self.system, &b).is_err() {
            return Err(self.window());
        }
        self.read_symbols(index, &o, &reader)?;
        Ok(index)
    }

    fn read_shared(
        &mut self,
        o: &Object,
        reader: &cap_common_elf::reader::Reader,
        path: &[u8],
    ) -> Result<(), Stop> {
        let h = reader.header();
        if self.first != NONE && h.bits != self.bits {
            return Err(self.error(
                b"K004",
                &[
                    path,
                    b": shared object word size does not match input objects",
                ],
            ));
        }
        let mut dynsym_idx = 0u32;
        let mut dynstr_idx = 0u32;
        let mut dynamic_idx = 0u32;
        let mut dynamic_str_idx = 0u32;
        let mut versym_idx = 0u32;
        let mut verdef_idx = 0u32;
        let mut i = 1u32;
        while i < h.section_count {
            let s = self.elf_section(o, reader, i)?;
            if s.kind == SectionType::Dynsym {
                dynsym_idx = i;
                dynstr_idx = s.link;
            } else if s.kind == SectionType::Dynamic {
                dynamic_idx = i;
                dynamic_str_idx = s.link;
            } else if s.kind == SectionType::GnuVersym {
                versym_idx = i;
            } else if s.kind == SectionType::GnuVerdef {
                verdef_idx = i;
            }
            i += 1;
        }
        let mut soname = [0u8; 128];
        let mut soname_len = 0usize;
        if dynamic_idx != 0 && dynamic_str_idx != 0 {
            let dyn_sec = self.elf_section(o, reader, dynamic_idx)?;
            let str_sec = self.elf_section(o, reader, dynamic_str_idx)?;
            let word = (h.bits / 8) as usize;
            let stride = 2 * word;
            let mut pos = 0u64;
            while pos + stride as u64 <= dyn_sec.size {
                let mut pair = [0u8; 16];
                self.elf_bytes(o, reader, dyn_sec.offset + pos, &mut pair[..stride])?;
                let tag = Field::get(&pair, 0, word);
                let val = Field::get(&pair, word, word);
                if tag == cap_common_elf::dynamic::Dynamic::NULL {
                    break;
                }
                if tag == cap_common_elf::dynamic::Dynamic::SONAME {
                    let mut tmp = [0u8; NAME];
                    let n = self.elf_name(o, reader, &str_sec, val as u32, &mut tmp)?;
                    let copy_n = if n > soname.len() { soname.len() } else { n };
                    soname[..copy_n].copy_from_slice(&tmp[..copy_n]);
                    soname_len = copy_n;
                    break;
                }
                pos += stride as u64;
            }
        }
        if soname_len == 0 {
            let mut start = 0usize;
            let mut k = 0usize;
            while k < path.len() {
                if path[k] == b'/' || path[k] == b'\\' {
                    start = k + 1;
                }
                k += 1;
            }
            let base = &path[start..];
            let copy_n = if base.len() > soname.len() {
                soname.len()
            } else {
                base.len()
            };
            soname[..copy_n].copy_from_slice(&base[..copy_n]);
            soname_len = copy_n;
        }
        if soname_len > 0 {
            let mut dup = false;
            let mut j = 0;
            while j < self.layout.needed_count {
                let len = self.layout.needed_lengths[j] as usize;
                if len == soname_len && self.layout.needed_names[j][..len] == soname[..soname_len] {
                    dup = true;
                    break;
                }
                j += 1;
            }
            if !dup && self.layout.needed_count < self.layout.needed.len() {
                let slot = self.layout.needed_count;
                self.layout.needed_names[slot][..soname_len].copy_from_slice(&soname[..soname_len]);
                self.layout.needed_lengths[slot] = soname_len as u8;
                self.layout.needed_files[slot] = o.file;
                self.layout.needed_count += 1;
            }
        }
        if dynsym_idx == 0 || dynstr_idx == 0 {
            return Ok(());
        }
        let table = self.elf_section(o, reader, dynsym_idx)?;
        let strings = self.elf_section(o, reader, dynstr_idx)?;
        let versym_sec = if versym_idx != 0 {
            Some(self.elf_section(o, reader, versym_idx)?)
        } else {
            None
        };
        let verdef_sec = if verdef_idx != 0 {
            Some(self.elf_section(o, reader, verdef_idx)?)
        } else {
            None
        };
        let mut batch = [Symbol::new(0, Binding::Local, 0, 0, 0); 32];
        let mut first = 1u64;
        loop {
            let n = self.elf_symbols(o, reader, &table, first, &mut batch)?;
            if n == 0 {
                break;
            }
            let mut k = 0;
            while k < n {
                let sym_idx = first + k as u64;
                let s = batch[k];
                k += 1;
                if s.binding == Binding::Local || s.section == Symbol::UNDEFINED {
                    continue;
                }
                let mut text = [0u8; NAME];
                let length = self.elf_name(o, reader, &strings, s.name, &mut text)?;
                if length == 0 {
                    continue;
                }
                let dir = self.dir();
                let id = match self.symbols.add(
                    &mut self.system,
                    &dir[..self.directory_length],
                    &text[..length],
                ) {
                    Some(id) => id,
                    None => return Err(self.window()),
                };
                let mut g = match self.symbols.get(&mut self.system, id) {
                    Some(g) => g,
                    None => return Err(self.window()),
                };
                g.flags |= crate::symbols::SHARED_DEF;
                if g.def == UNDEFINED && g.kind == 0 {
                    g.kind = s.kind;
                }
                if !self.symbols.set(&mut self.system, id, &g) {
                    return Err(self.window());
                }
                if let Some(ref vs) = versym_sec
                    && let Some(ref vd) = verdef_sec
                    && sym_idx * 2 + 2 <= vs.size
                {
                    let mut vbytes = [0u8; 2];
                    self.elf_bytes(o, reader, vs.offset + sym_idx * 2, &mut vbytes)?;
                    let vndx = cap_common_elf::version::Version::read_versym(&vbytes) & 0x7fff;
                    if vndx >= 2 {
                        let mut vpos = 0u64;
                        while vpos + cap_common_elf::version::Version::VERDEF_SIZE as u64 <= vd.size
                        {
                            let mut vdb = [0u8; cap_common_elf::version::Version::VERDEF_SIZE];
                            self.elf_bytes(o, reader, vd.offset + vpos, &mut vdb)?;
                            let (_, _, ndx, cnt, _, aux, next) =
                                cap_common_elf::version::Version::read_verdef(&vdb);
                            if ndx == vndx && cnt > 0 && vpos + aux as u64 + 8 <= vd.size {
                                let mut vda = [0u8; cap_common_elf::version::Version::VERDAUX_SIZE];
                                self.elf_bytes(
                                    o,
                                    reader,
                                    vd.offset + vpos + aux as u64,
                                    &mut vda,
                                )?;
                                let (vname_off, _) =
                                    cap_common_elf::version::Version::read_verdaux(&vda);
                                let mut vname = [0u8; 256];
                                let vn_len =
                                    self.elf_name(o, reader, &strings, vname_off, &mut vname)?;
                                if vn_len > 0 && soname_len > 0 {
                                    self.versioning.record_shared_sym(
                                        id,
                                        &soname[..soname_len],
                                        &vname[..vn_len],
                                    );
                                }
                                break;
                            }
                            if next == 0 {
                                break;
                            }
                            vpos += next as u64;
                        }
                    }
                }
            }
            first += n as u64;
        }
        Ok(())
    }

    fn read_symbols(
        &mut self,
        index: u32,
        o: &Object,
        reader: &cap_common_elf::reader::Reader,
    ) -> Result<(), Stop> {
        let mut zero = [0u8; 12];
        Field::set(&mut zero, 0, 4, NONE as u64);
        let mut i = 0;
        while i < o.symbol_count {
            if self.map.add(&mut self.system, &zero).is_err() {
                return Err(self.window());
            }
            i += 1;
        }
        if o.symtab == 0 {
            return Ok(());
        }
        let table = self.elf_section(o, reader, o.symtab)?;
        let strings = self.elf_section(o, reader, o.strtab)?;
        let mut batch = [Symbol::new(0, Binding::Local, 0, 0, 0); 32];
        let mut first = 1u64;
        loop {
            let n = self.elf_symbols(o, reader, &table, first, &mut batch)?;
            if n == 0 {
                break;
            }
            let mut k = 0;
            while k < n {
                let mut s = batch[k];
                if s.section != Symbol::UNDEFINED
                    && s.section < o.section_count
                    && self.part(o.parts as u32 + s.section)?.state & DISCARDED != 0
                {
                    s.section = Symbol::UNDEFINED;
                }
                if s.binding != Binding::Local {
                    let mut text = [0u8; NAME];
                    let length = self.elf_name(o, reader, &strings, s.name, &mut text)?;
                    let id = self.resolve(index, o, &text[..length], &s)?;
                    self.set_mapped(o, (first + k as u64) as u32, id, 0, 0)?;
                }
                k += 1;
            }
            first += n as u64;
        }
        Ok(())
    }

    fn resolve(&mut self, index: u32, o: &Object, name: &[u8], s: &Symbol) -> Result<u32, Stop> {
        let dir = self.dir();
        let id = match self
            .symbols
            .add(&mut self.system, &dir[..self.directory_length], name)
        {
            Some(id) => id,
            None => return Err(self.window()),
        };
        let mut g = match self.symbols.get(&mut self.system, id) {
            Some(g) => g,
            None => return Err(self.window()),
        };
        let v = s.visibility & 3;
        let old = g.visibility & 3;
        if v != 0 && (old == 0 || v < old) {
            g.visibility = v;
        }
        let weak = s.binding == Binding::Weak;
        if s.section == Symbol::UNDEFINED {
            g.refs |= if weak { WEAK_REF } else { STRONG_REF };
            if g.referrer == NONE {
                g.referrer = index;
            }
            if g.def == UNDEFINED && g.kind == 0 {
                g.kind = s.kind;
            }
        } else {
            let def = if s.section == Symbol::ABSOLUTE {
                ABSOLUTE
            } else if s.section == Symbol::COMMON {
                COMMON
            } else {
                IN_SECTION
            };
            let take = if g.def == UNDEFINED {
                true
            } else if def == COMMON {
                if g.def == COMMON {
                    if s.size > g.size {
                        g.size = s.size;
                    }
                    if s.value > g.align {
                        g.align = s.value;
                    }
                }
                false
            } else if g.def == COMMON {
                !weak
            } else if weak {
                false
            } else if g.weak() {
                true
            } else {
                self.duplicate(id, &g, o)?;
                false
            };
            if take {
                g.def = def;
                g.binding = if weak { 2 } else { 1 };
                g.kind = s.kind;
                g.object = index;
                g.section = s.section;
                g.value = s.value;
                g.size = s.size;
                if def == COMMON {
                    g.align = s.value;
                    g.value = 0;
                }
            }
        }
        if !self.symbols.set(&mut self.system, id, &g) {
            return Err(self.window());
        }
        Ok(id)
    }
}

impl Object {
    pub fn new(file: u32, base: u64, header: u64) -> Object {
        Object {
            file,
            bits: 0,
            member: (header != 0) as u8,
            base,
            header,
            flags: 0,
            section_count: 0,
            symtab: 0,
            strtab: 0,
            symbol_count: 0,
            locals: 0,
            names: 0,
            parts: 0,
            map: 0,
            name: 0,
            name_length: 0,
            out_first: 0,
            out_count: 0,
            archive_file: NONE,
        }
    }

    pub fn read(b: &[u8]) -> Object {
        Object {
            file: Field::get(b, 0, 4) as u32,
            bits: b[4] as u32,
            member: b[5],
            base: Field::get(b, 8, 8),
            header: Field::get(b, 16, 8),
            flags: Field::get(b, 24, 4) as u32,
            section_count: Field::get(b, 28, 4) as u32,
            symtab: Field::get(b, 32, 4) as u32,
            symbol_count: Field::get(b, 36, 4) as u32,
            locals: Field::get(b, 40, 4) as u32,
            strtab: Field::get(b, 44, 4) as u32,
            parts: Field::get(b, 48, 8),
            map: Field::get(b, 56, 8),
            names: Field::get(b, 64, 4) as u32,
            name_length: Field::get(b, 68, 4) as u32,
            name: Field::get(b, 72, 8),
            out_first: Field::get(b, 80, 4) as u32,
            out_count: Field::get(b, 84, 4) as u32,
            archive_file: Field::get(b, 88, 4) as u32,
        }
    }

    pub fn write(&self, b: &mut [u8]) {
        Field::set(b, 0, 4, self.file as u64);
        b[4] = self.bits as u8;
        b[5] = self.member;
        b[6] = 0;
        b[7] = 0;
        Field::set(b, 8, 8, self.base);
        Field::set(b, 16, 8, self.header);
        Field::set(b, 24, 4, self.flags as u64);
        Field::set(b, 28, 4, self.section_count as u64);
        Field::set(b, 32, 4, self.symtab as u64);
        Field::set(b, 36, 4, self.symbol_count as u64);
        Field::set(b, 40, 4, self.locals as u64);
        Field::set(b, 44, 4, self.strtab as u64);
        Field::set(b, 48, 8, self.parts);
        Field::set(b, 56, 8, self.map);
        Field::set(b, 64, 4, self.names as u64);
        Field::set(b, 68, 4, self.name_length as u64);
        Field::set(b, 72, 8, self.name);
        Field::set(b, 80, 4, self.out_first as u64);
        Field::set(b, 84, 4, self.out_count as u64);
        Field::set(b, 88, 4, self.archive_file as u64);
        Field::set(b, 92, 4, 0);
    }
}

fn default_flavour(flags: u32, out: &mut [u8; CAPABILITIES]) -> usize {
    let text: &[u8] = if flags & Header::CHERIOT != 0 {
        b":format :cheriot :checked :hardware :hybrid false"
    } else if flags & (Header::CHERIABI | Header::CAP_MODE) == (Header::CHERIABI | Header::CAP_MODE)
    {
        if flags & cap_common_riscv::flavour::EF_RISCV_RVY_V1_0 != 0 {
            b":format :y :checked :hardware :hybrid false :rvy-profile :rvy-1.0"
        } else {
            b":format :y :checked :hardware :hybrid false"
        }
    } else {
        b":format :none :checked :erased :hybrid false"
    };
    out[..text.len()].copy_from_slice(text);
    text.len()
}

fn describe(bits: u32, flags: u32, cheri: &[u8], out: &mut [u8; 160]) -> usize {
    let mut n = append(out, 0, if bits == 64 { b"rv64" } else { b"rv32" });
    if flags & Header::RVE != 0 {
        n = append(out, n, b"e");
    }
    n = append(
        out,
        n,
        match flags & Header::FLOAT_QUAD {
            Header::FLOAT_SINGLE => b" float-abi f",
            Header::FLOAT_DOUBLE => b" float-abi d",
            Header::FLOAT_QUAD => b" float-abi q",
            _ => b" float-abi soft",
        },
    );
    if flags & cap_common_riscv::flavour::EF_RISCV_RVY_V1_0 != 0 {
        n = append(out, n, b" rvy-1.0");
    } else if flags & Header::CHERIOT == 0
        && flags & (Header::CHERIABI | Header::CAP_MODE) == (Header::CHERIABI | Header::CAP_MODE)
    {
        n = append(out, n, b" rvy-0.9.10");
    }
    n = append(out, n, b" capabilities {");
    n = append(out, n, cheri);
    append(out, n, b"}")
}

fn flavour(description: &[u8], out: &mut [u8; CAPABILITIES]) -> usize {
    let key = b":capabilities {";
    let mut i = 0;
    while i + key.len() <= description.len() {
        if &description[i..i + key.len()] == key {
            let mut n = 0;
            let mut j = i + key.len();
            while j < description.len() && description[j] != b'}' && n < CAPABILITIES {
                out[n] = description[j];
                n += 1;
                j += 1;
            }
            return n;
        }
        i += 1;
    }
    let none = b":format :none :checked :erased :hybrid false";
    out[..none.len()].copy_from_slice(none);
    none.len()
}
