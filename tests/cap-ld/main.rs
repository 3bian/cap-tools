// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod capability;
mod cheriot;
mod facts;
mod firmware;
mod kinds;
mod layout;
mod load;
mod relax;
mod relocations;
mod runtime;
mod runtime_sources;

use std::path::{Path, PathBuf};
use std::process::Command;

use cap_common_elf::binding::Binding;
use cap_common_elf::field::Field;
use cap_common_elf::flags::Flags;
use cap_common_elf::header::Header;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::relocation_type::RelocationType;
use cap_common_elf::section::Section;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::symbol::Symbol;

pub fn scratch(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cap-ld-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn link(dir: &Path, args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_cap-ld"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

pub fn link_ok(dir: &Path, args: &[&str]) {
    let (status, err) = link(dir, args);
    assert_eq!(status, 0, "cap-ld {args:?} failed:\n{err}");
}

#[derive(Clone)]
pub enum Def {
    Undefined,
    Absolute,
    Common,
    In(&'static str),
}

#[derive(Clone)]
pub struct Sym {
    pub name: String,
    pub binding: Binding,
    pub kind: u8,
    pub def: Def,
    pub value: u64,
    pub size: u64,
    pub visibility: u8,
}

#[derive(Clone)]
pub struct Rel {
    pub offset: u64,
    pub symbol: String,
    pub kind: u32,
    pub addend: i64,
}

#[derive(Clone)]
pub struct Sec {
    pub name: &'static str,
    pub kind: SectionType,
    pub flags: u64,
    pub align: u64,
    pub data: Vec<u8>,
    pub size: u64,
    pub relocations: Vec<Rel>,
}

pub struct Obj {
    pub bits: u32,
    pub flags: u32,
    pub sections: Vec<Sec>,
    pub symbols: Vec<Sym>,
    pub cheri: Option<&'static str>,
}

pub fn capabilities(flavour: &str) -> &'static str {
    match flavour {
        "y" => ":format :y :checked :hardware :hybrid false",
        "cheriot" => ":format :cheriot :checked :hardware :hybrid false",
        "soft-y" => ":format :y :checked :software :hybrid false",
        "soft-cheriot" => ":format :cheriot :checked :software :hybrid false",
        _ => ":format :none :checked :erased :hybrid false",
    }
}

pub const ALLOC: u64 = Flags::ALLOC;
pub const WRITE: u64 = Flags::WRITE;
pub const EXEC: u64 = Flags::EXECUTE;
pub const TLS: u64 = Flags::TLS;

impl Obj {
    pub fn new(bits: u32) -> Obj {
        Obj {
            bits,
            flags: Header::RVC,
            sections: Vec::new(),
            symbols: Vec::new(),
            cheri: None,
        }
    }

    pub fn section(&mut self, name: &'static str, flags: u64, align: u64, data: &[u8]) -> &mut Obj {
        self.sections.push(Sec {
            name,
            kind: SectionType::Progbits,
            flags,
            align,
            data: data.to_vec(),
            size: data.len() as u64,
            relocations: Vec::new(),
        });
        self
    }

    pub fn text(&mut self, name: &'static str, data: &[u8]) -> &mut Obj {
        self.section(name, ALLOC | EXEC, 2, data)
    }

    pub fn nobits(&mut self, name: &'static str, flags: u64, align: u64, size: u64) -> &mut Obj {
        self.sections.push(Sec {
            name,
            kind: SectionType::Nobits,
            flags,
            align,
            data: Vec::new(),
            size,
            relocations: Vec::new(),
        });
        self
    }

    pub fn riscv_attributes(&mut self, data: &[u8]) -> &mut Obj {
        self.sections.push(Sec {
            name: ".riscv.attributes",
            kind: SectionType::RiscvAttributes,
            flags: 0,
            align: 1,
            data: data.to_vec(),
            size: data.len() as u64,
            relocations: Vec::new(),
        });
        self
    }

    fn sym(&mut self, name: &str, binding: Binding, kind: u8, def: Def, value: u64) -> &mut Obj {
        self.symbols.push(Sym {
            name: name.to_string(),
            binding,
            kind,
            def,
            value,
            size: 0,
            visibility: 0,
        });
        self
    }

    pub fn global(&mut self, name: &str, section: &'static str, value: u64) -> &mut Obj {
        self.sym(
            name,
            Binding::Global,
            Symbol::FUNCTION,
            Def::In(section),
            value,
        )
    }

    pub fn hidden(&mut self, name: &str, section: &'static str, value: u64) -> &mut Obj {
        self.global(name, section, value);
        self.symbols.last_mut().unwrap().visibility = 2;
        self
    }

    pub fn object_symbol(
        &mut self,
        name: &str,
        section: &'static str,
        value: u64,
        size: u64,
    ) -> &mut Obj {
        self.sym(
            name,
            Binding::Global,
            Symbol::OBJECT,
            Def::In(section),
            value,
        );
        self.symbols.last_mut().unwrap().size = size;
        self
    }

    pub fn tls(&mut self, name: &str, section: &'static str, value: u64) -> &mut Obj {
        self.sym(name, Binding::Global, Symbol::TLS, Def::In(section), value)
    }

    pub fn tls_undefined(&mut self, name: &str) -> &mut Obj {
        self.sym(name, Binding::Global, Symbol::TLS, Def::Undefined, 0)
    }

    pub fn ifunc(&mut self, name: &str, section: &'static str, value: u64) -> &mut Obj {
        self.sym(name, Binding::Global, 10, Def::In(section), value)
    }

    pub fn weak(&mut self, name: &str, section: &'static str, value: u64) -> &mut Obj {
        self.sym(
            name,
            Binding::Weak,
            Symbol::FUNCTION,
            Def::In(section),
            value,
        )
    }

    pub fn local(&mut self, name: &str, section: &'static str, value: u64) -> &mut Obj {
        self.sym(
            name,
            Binding::Local,
            Symbol::NOTYPE,
            Def::In(section),
            value,
        )
    }

    pub fn undefined(&mut self, name: &str) -> &mut Obj {
        self.sym(name, Binding::Global, Symbol::NOTYPE, Def::Undefined, 0)
    }

    pub fn vendor(&mut self, name: &str) -> &mut Obj {
        self.sym(name, Binding::Local, Symbol::NOTYPE, Def::Undefined, 0)
    }

    pub fn weak_undefined(&mut self, name: &str) -> &mut Obj {
        self.sym(name, Binding::Weak, Symbol::NOTYPE, Def::Undefined, 0)
    }

    pub fn absolute(&mut self, name: &str, value: u64) -> &mut Obj {
        self.sym(name, Binding::Global, Symbol::NOTYPE, Def::Absolute, value)
    }

    pub fn common(&mut self, name: &str, size: u64, align: u64) -> &mut Obj {
        self.sym(name, Binding::Global, Symbol::OBJECT, Def::Common, align);
        self.symbols.last_mut().unwrap().size = size;
        self
    }

    pub fn rel(&mut self, offset: u64, kind: u32, symbol: &str, addend: i64) -> &mut Obj {
        self.sections.last_mut().unwrap().relocations.push(Rel {
            offset,
            symbol: symbol.to_string(),
            kind,
            addend,
        });
        self
    }

    pub fn bytes(&self) -> Vec<u8> {
        let bits = self.bits;
        let word = if bits == 64 { 8 } else { 4 };
        let mut names: Vec<String> = vec![String::new()];
        for s in &self.sections {
            names.push(s.name.to_string());
        }
        let user = self.sections.len();
        let mut rela_of = Vec::new();
        for (i, s) in self.sections.iter().enumerate() {
            if !s.relocations.is_empty() {
                rela_of.push(i);
                names.push(format!(".rela{}", s.name));
            }
        }
        let note_index = if self.cheri.is_some() {
            names.push(".note.cap.target".to_string());
            Some(names.len() - 1)
        } else {
            None
        };
        names.push(".symtab".to_string());
        let symtab = names.len() - 1;
        names.push(".strtab".to_string());
        let strtab = names.len() - 1;
        names.push(".shstrtab".to_string());
        let shstrtab = names.len() - 1;
        let index_of = |name: &str| 1 + self.sections.iter().position(|s| s.name == name).unwrap();

        let mut strings = vec![0u8];
        let mut add_string = |s: &str| -> u32 {
            if s.is_empty() {
                return 0;
            }
            let at = strings.len() as u32;
            strings.extend_from_slice(s.as_bytes());
            strings.push(0);
            at
        };
        let mut symbols = vec![Symbol::new(0, Binding::Local, 0, 0, 0)];
        let mut symbol_names: Vec<String> = vec![String::new()];
        for (i, s) in self.sections.iter().enumerate() {
            symbols.push(Symbol::new(
                0,
                Binding::Local,
                Symbol::SECTION,
                (i + 1) as u32,
                0,
            ));
            symbol_names.push(format!("section {}", s.name));
        }
        let ordered: Vec<&Sym> = self
            .symbols
            .iter()
            .filter(|s| s.binding == Binding::Local)
            .chain(self.symbols.iter().filter(|s| s.binding != Binding::Local))
            .collect();
        let mut first_global = symbols.len();
        for s in &ordered {
            if s.binding == Binding::Local {
                first_global += 1;
            }
            let section = match s.def {
                Def::Undefined => Symbol::UNDEFINED,
                Def::Absolute => Symbol::ABSOLUTE,
                Def::Common => Symbol::COMMON,
                Def::In(n) => index_of(n) as u32,
            };
            let mut sym = Symbol::new(add_string(&s.name), s.binding, s.kind, section, s.value);
            sym.size = s.size;
            sym.visibility = s.visibility;
            symbols.push(sym);
            symbol_names.push(s.name.clone());
        }
        let symbol_index = |name: &str| {
            symbol_names
                .iter()
                .position(|n| n == name)
                .unwrap_or_else(|| panic!("no symbol {name}")) as u32
        };

        let mut shnames = vec![0u8];
        let mut name_at = Vec::new();
        for n in &names {
            if n.is_empty() {
                name_at.push(0u32);
            } else {
                name_at.push(shnames.len() as u32);
                shnames.extend_from_slice(n.as_bytes());
                shnames.push(0);
            }
        }

        let mut contents: Vec<(Vec<u8>, Section)> = Vec::new();
        for (i, s) in self.sections.iter().enumerate() {
            let mut h = Section::new(name_at[i + 1], s.kind, Flags::new(s.flags), s.size, s.align);
            if s.kind == SectionType::Nobits {
                h.size = s.size;
            }
            contents.push((s.data.clone(), h));
        }
        for &i in &rela_of {
            let mut bytes = Vec::new();
            for r in &self.sections[i].relocations {
                let sym = if r.symbol.is_empty() {
                    0
                } else {
                    symbol_index(&r.symbol)
                };
                let rel =
                    Relocation::new(r.offset, sym, RelocationType::from_number(r.kind), r.addend);
                let mut b = [0u8; 24];
                let n = rel.write(bits, &mut b).ok().unwrap();
                bytes.extend_from_slice(&b[..n]);
            }
            let k = names
                .iter()
                .position(|n| *n == format!(".rela{}", self.sections[i].name))
                .unwrap();
            let mut h = Section::new(
                name_at[k],
                SectionType::Rela,
                Flags::new(Flags::INFO_LINK),
                bytes.len() as u64,
                word,
            );
            h.entry_size = Relocation::size(bits) as u64;
            h.link = symtab as u32;
            h.info = (i + 1) as u32;
            contents.push((bytes, h));
        }
        if let (Some(k), Some(cheri)) = (note_index, self.cheri) {
            let text = format!(
                "(target {{:name \"rv{bits}imac\" :isa \"rv{bits}imac\" :abi :none :capabilities {{{}}} :code-model :medlow :environment :hosted :allow-draft {{}}}})",
                capabilities(cheri)
            );
            let note = cap_common_elf::note::Note::new(b"Cap", 1, text.as_bytes())
                .ok()
                .unwrap();
            let mut b = vec![0u8; note.size()];
            note.write(&mut b).ok().unwrap();
            let h = Section::new(
                name_at[k],
                SectionType::Note,
                Flags::new(0),
                b.len() as u64,
                4,
            );
            contents.push((b, h));
        }
        let mut symbytes = Vec::new();
        for s in &symbols {
            let mut b = [0u8; 24];
            let n = s.write(bits, &mut b).ok().unwrap();
            symbytes.extend_from_slice(&b[..n]);
        }
        let mut h = Section::new(
            name_at[symtab],
            SectionType::Symtab,
            Flags::new(0),
            symbytes.len() as u64,
            word,
        );
        h.entry_size = Symbol::size(bits) as u64;
        h.link = strtab as u32;
        h.info = first_global as u32;
        contents.push((symbytes, h));
        let h = Section::new(
            name_at[strtab],
            SectionType::Strtab,
            Flags::new(0),
            strings.len() as u64,
            1,
        );
        contents.push((strings.clone(), h));
        let h = Section::new(
            name_at[shstrtab],
            SectionType::Strtab,
            Flags::new(0),
            shnames.len() as u64,
            1,
        );
        contents.push((shnames.clone(), h));
        let _ = user;

        let mut file = vec![0u8; Header::size(bits)];
        let mut headers = vec![Section::new(0, SectionType::Null, Flags::new(0), 0, 0)];
        for (data, mut h) in contents {
            let align = h.align.max(1) as usize;
            while !file.len().is_multiple_of(align) {
                file.push(0);
            }
            h.offset = file.len() as u64;
            if h.kind != SectionType::Nobits {
                file.extend_from_slice(&data);
            }
            headers.push(h);
        }
        while !file.len().is_multiple_of(8) {
            file.push(0);
        }
        let shoff = file.len() as u64;
        for h in &headers {
            let mut b = [0u8; 64];
            let n = h.write(bits, &mut b).ok().unwrap();
            file.extend_from_slice(&b[..n]);
        }
        let mut header = Header::new(bits, Header::RELOCATABLE);
        header.flags = self.flags;
        header.sections = shoff;
        header.section_count = headers.len() as u32;
        header.names = shstrtab as u32;
        let mut b = [0u8; 64];
        let n = header.write(&mut b).ok().unwrap();
        file[..n].copy_from_slice(&b[..n]);
        file
    }

    pub fn save(&self, dir: &Path, name: &str) {
        std::fs::write(dir.join(name), self.bytes()).unwrap();
    }
}

pub fn archive(dir: &Path, name: &str, members: &[(&str, &Obj)]) {
    let mut index: Vec<(String, usize)> = Vec::new();
    for (i, (_, o)) in members.iter().enumerate() {
        for s in &o.symbols {
            if s.binding != Binding::Local && !matches!(s.def, Def::Undefined) {
                index.push((s.name.clone(), i));
            }
        }
    }
    let names_size: usize = index.iter().map(|(n, _)| n.len() + 1).sum();
    let index_size = 4 + 4 * index.len() + names_size;
    let index_padded = index_size + (index_size & 1);
    let mut offsets = Vec::new();
    let mut at = 8 + 60 + index_padded;
    let bodies: Vec<Vec<u8>> = members.iter().map(|(_, o)| o.bytes()).collect();
    for b in &bodies {
        offsets.push(at);
        at += 60 + b.len() + (b.len() & 1);
    }
    let header = |name: &str, size: usize| -> Vec<u8> {
        let mut h = format!(
            "{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}",
            name, 0, 0, 0, 644, size
        )
        .into_bytes();
        h.extend_from_slice(b"`\n");
        h
    };
    let mut out = b"!<arch>\n".to_vec();
    out.extend(header("/", index_padded));
    out.extend_from_slice(&(index.len() as u32).to_be_bytes());
    for (_, m) in &index {
        out.extend_from_slice(&(offsets[*m] as u32).to_be_bytes());
    }
    for (n, _) in &index {
        out.extend_from_slice(n.as_bytes());
        out.push(0);
    }
    if index_size & 1 == 1 {
        out.push(b'\n');
    }
    for ((name, _), b) in members.iter().zip(&bodies) {
        out.extend(header(&format!("{name}/"), b.len()));
        out.extend_from_slice(b);
        if b.len() & 1 == 1 {
            out.push(b'\n');
        }
    }
    std::fs::write(dir.join(name), out).unwrap();
}

pub struct OutSection {
    pub name: String,
    pub kind: u32,
    pub flags: u64,
    pub address: u64,
    pub offset: u64,
    pub size: u64,
    pub align: u64,
    pub link: u32,
    pub info: u32,
}

pub struct OutSymbol {
    pub name: String,
    pub value: u64,
    pub section: u32,
    pub binding: u8,
    pub kind: u8,
}

pub struct Elf {
    pub bytes: Vec<u8>,
    pub bits: u32,
    pub kind: u16,
    pub entry: u64,
    pub flags: u32,
    pub sections: Vec<OutSection>,
    pub segments: Vec<cap_common_elf::segment::Segment>,
}

impl Elf {
    pub fn read(path: &Path) -> Elf {
        let bytes = std::fs::read(path).unwrap();
        let header = Header::read(&bytes).ok().unwrap();
        let bits = header.bits;
        let mut raw = Vec::new();
        for i in 0..header.section_count {
            let at = header.sections as usize + i as usize * Section::size(bits);
            raw.push(Section::read(bits, &bytes[at..]));
        }
        let names = raw
            .get(header.names as usize)
            .map(|s| s.offset as usize)
            .unwrap_or(0);
        let sections = raw
            .iter()
            .map(|s| OutSection {
                name: cstr(&bytes, names + s.name as usize),
                kind: s.kind.number(),
                flags: s.flags.bits,
                address: s.address,
                offset: s.offset,
                size: s.size,
                align: s.align,
                link: s.link,
                info: s.info,
            })
            .collect();
        let mut segments = Vec::new();
        for i in 0..header.segment_count {
            let at = header.segments as usize
                + i as usize * cap_common_elf::segment::Segment::size(bits);
            segments.push(cap_common_elf::segment::Segment::read(bits, &bytes[at..]));
        }
        Elf {
            bits,
            kind: header.kind,
            entry: header.entry,
            flags: header.flags,
            sections,
            segments,
            bytes,
        }
    }

    pub fn section(&self, name: &str) -> &OutSection {
        self.sections
            .iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("no section {name}"))
    }

    pub fn has(&self, name: &str) -> bool {
        self.sections.iter().any(|s| s.name == name)
    }

    pub fn contents(&self, name: &str) -> &[u8] {
        let s = self.section(name);
        &self.bytes[s.offset as usize..(s.offset + s.size) as usize]
    }

    pub fn at(&self, address: u64, length: usize) -> &[u8] {
        for s in &self.sections {
            if s.flags & ALLOC != 0
                && s.kind != 8
                && address >= s.address
                && address + length as u64 <= s.address + s.size
            {
                let o = (s.offset + address - s.address) as usize;
                return &self.bytes[o..o + length];
            }
        }
        panic!("no bytes at {address:#x}");
    }

    pub fn symbols(&self, table: &str) -> Vec<OutSymbol> {
        if !self.has(table) {
            return Vec::new();
        }
        let s = self.section(table);
        let strings = &self.sections[s.link as usize];
        let size = Symbol::size(self.bits);
        (0..s.size as usize / size)
            .map(|i| {
                let sym = Symbol::read(self.bits, &self.bytes[s.offset as usize + i * size..]);
                OutSymbol {
                    name: cstr(&self.bytes, strings.offset as usize + sym.name as usize),
                    value: sym.value,
                    section: sym.section,
                    binding: sym.binding.number(),
                    kind: sym.kind,
                }
            })
            .collect()
    }

    pub fn symbol(&self, name: &str) -> u64 {
        self.symbols(".symtab")
            .iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("no symbol {name}"))
            .value
    }

    pub fn relocations(&self, table: &str) -> Vec<Relocation> {
        let s = self.section(table);
        let size = Relocation::size(self.bits);
        (0..s.size as usize / size)
            .map(|i| Relocation::read(self.bits, &self.bytes[s.offset as usize + i * size..]))
            .collect()
    }

    pub fn table(&self) -> String {
        let mut out = String::new();
        for s in &self.sections[1..] {
            out.push_str(&format!(
                "{:<20} type={} flags={:#x} address={:#x} size={:#x} align={}\n",
                s.name, s.kind, s.flags, s.address, s.size, s.align
            ));
        }
        for p in &self.segments {
            out.push_str(&format!(
                "segment type={:#x} flags={} address={:#x} file={:#x} memory={:#x}\n",
                p.kind, p.flags, p.address, p.file_size, p.memory_size
            ));
        }
        out
    }
}

fn cstr(bytes: &[u8], at: usize) -> String {
    let end = bytes[at..].iter().position(|&b| b == 0).unwrap() + at;
    String::from_utf8_lossy(&bytes[at..end]).to_string()
}

pub fn word(bytes: &[u8], width: usize) -> u64 {
    Field::get(bytes, 0, width)
}

pub fn golden(name: &str, actual: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/cap-ld/data")
        .join(name);
    if std::env::var("CAP_BLESS").is_ok() {
        std::fs::write(&path, actual).unwrap();
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(actual, expected, "golden {name} differs");
}

pub fn nops(n: usize) -> Vec<u8> {
    [0x13u8, 0, 0, 0].repeat(n)
}
