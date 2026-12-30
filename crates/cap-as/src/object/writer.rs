// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::form_index::FormIndex;
use cap_common::system::access::Access;
use cap_common::text::number::decimal;
use cap_common::window::input::Input;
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
use cap_common_riscv::flavour::{Flavour, RvyProfile};
use crate::assembler::Assembler;
use crate::fault::Fault;
use crate::object::sections::NO_GROUP;
use crate::object::sections::{MAX_SUBSECTIONS, NONE, SECTION_NAME};
use crate::object::symbols::{ABSOLUTE, DEFINED, GLOBAL, LOCAL, NAMED, Symbol, USED, VARIANT, WEAK};

const ATTRIBUTES: usize = 1024;

impl Assembler {
    fn apply_symvers(&mut self) -> Result<(), Fault> {
        let count = self.symver_count;
        let mut i = 0;
        while i < count {
            let (src_id, alias_id, mut remove) = self.symvers[i];
            i += 1;
            let mut src = self.symbol(src_id)?;
            let mut abuf = [0u8; 512];
            let alen = self.text(alias_id, &mut abuf);
            let mut first_at = alen;
            let mut at_count = 0usize;
            let mut k = 0;
            while k < alen {
                if abuf[k] == b'@' {
                    if first_at == alen {
                        first_at = k;
                    }
                    at_count += 1;
                } else if first_at != alen {
                    break;
                }
                k += 1;
            }
            if first_at == alen || at_count == 0 {
                continue;
            }
            let ver_start = first_at + at_count;
            let mut norm = [0u8; 512];
            let target_id = if at_count >= 3 {
                let want_at = if src.has(DEFINED) { 2 } else { 1 };
                if src.has(DEFINED) {
                    remove = true;
                }
                let mut pos = 0;
                norm[..first_at].copy_from_slice(&abuf[..first_at]);
                pos += first_at;
                let mut a = 0;
                while a < want_at {
                    norm[pos] = b'@';
                    pos += 1;
                    a += 1;
                }
                let vlen = alen - ver_start;
                norm[pos..pos + vlen].copy_from_slice(&abuf[ver_start..alen]);
                pos += vlen;
                self.intern(&norm[..pos])?
            } else {
                alias_id
            };
            if !src.has(DEFINED) {
                src.flags |= NAMED | USED;
                self.set_symbol(src_id, &src)?;
                if self.symver_rename_count < crate::assembler::SYMVERS {
                    self.symver_renames[self.symver_rename_count] = (src_id, target_id);
                    self.symver_rename_count += 1;
                }
                continue;
            }
            let mut target = self.symbol(target_id)?;
            target.section = src.section;
            target.value = src.value;
            target.size = src.size;
            target.sized = src.sized;
            target.kind = src.kind;
            let bind_flag = if src.has(WEAK) { WEAK } else { GLOBAL };
            target.flags = (src.flags & !(LOCAL | GLOBAL | WEAK)) | DEFINED | NAMED | bind_flag;
            self.set_symbol(target_id, &target)?;
            if remove && src_id != target_id {
                src.flags &= !(GLOBAL | WEAK);
                src.flags |= LOCAL;
                self.set_symbol(src_id, &src)?;
            }
        }
        Ok(())
    }

    fn build_embed_summary(&mut self, summary: &mut [u8; 4096]) -> Result<(usize, u64), Fault> {
        if self.embed_lisp_length == 0 {
            return Ok((0, 0));
        }
        let mut pbuf = [0u8; crate::assembler::PATH];
        let plen = self.embed_lisp_length;
        pbuf[..plen].copy_from_slice(&self.embed_lisp[..plen]);
        let file_size = match self.system.size(&pbuf[..plen]) {
            Ok(sz) => sz,
            Err(_) => {
                return Err(Fault::bare(
                    b"C006",
                    &[&pbuf[..plen], b": cannot stat embedded CAP LISP"],
                ));
            }
        };
        let f = match self.system.open(&pbuf[..plen], Access::Read) {
            Ok(fd) => fd,
            Err(_) => {
                return Err(Fault::bare(
                    b"C006",
                    &[&pbuf[..plen], b": cannot open embedded CAP LISP"],
                ));
            }
        };
        let mut input = match Input::new(&mut self.system, f, None, self.pages) {
            Ok(inp) => inp,
            Err(_) => {
                self.system.close(f);
                return Err(Fault::bare(b"C006", &[b"cannot read embedded CAP LISP"]));
            }
        };
        let dir = self.directory;
        let dn = self.directory_length;
        let mut fidx = match FormIndex::build(&mut self.system, &mut input, &dir[..dn]) {
            Ok(fi) => fi,
            Err(_) => {
                input.finish();
                self.system.close(f);
                return Err(Fault::bare(b"C006", &[b"cannot index embedded CAP LISP"]));
            }
        };
        let mut pos = 0usize;
        let prefix = b";; cap-lisp-summary {:forms ";
        summary[pos..pos + prefix.len()].copy_from_slice(prefix);
        pos += prefix.len();
        let count = fidx.count();
        let mut dbuf = [0u8; 20];
        let dlen = decimal(count, &mut dbuf);
        summary[pos..pos + dlen].copy_from_slice(&dbuf[..dlen]);
        pos += dlen;
        let mid = b", :symbols [";
        summary[pos..pos + mid.len()].copy_from_slice(mid);
        pos += mid.len();
        let mut i = 0u64;
        let mut wrote_syms = 0usize;
        while i < count && wrote_syms < 64 && pos + 80 < summary.len() {
            if let Ok(entry) = fidx.entry(&mut self.system, i) {
                let mut nbuf = [0u8; 64];
                if let Ok(nl) = fidx.name_bytes(&mut self.system, &entry, &mut nbuf)
                    && nl > 0
                {
                    if wrote_syms > 0 {
                        summary[pos] = b' ';
                        pos += 1;
                    }
                    summary[pos..pos + nl].copy_from_slice(&nbuf[..nl]);
                    pos += nl;
                    wrote_syms += 1;
                }
            }
            i += 1;
        }
        let tail = b"]}\n";
        summary[pos..pos + tail.len()].copy_from_slice(tail);
        pos += tail.len();
        fidx.finish(&mut self.system);
        input.finish();
        self.system.close(f);
        Ok((pos, file_size))
    }

    fn build_target_note(&self) -> Result<Note, Fault> {
        let base = match Note::target(&self.target) {
            Ok(n) => n,
            Err(e) => return Err(elf(e)),
        };
        if self.flavour != Flavour::Y || self.rvy_profile != RvyProfile::V1_0 {
            return Ok(base);
        }
        let desc = base.description();
        let mut out = [0u8; cap_common_elf::note::DESCRIPTION];
        let suffix = b" :rvy-profile :rvy-1.0";
        if desc.len() + suffix.len() > out.len() {
            return Err(elf(Error::Limit));
        }
        let mut cut = desc.len();
        while cut > 0 && desc[cut - 1] != b'}' {
            cut -= 1;
        }
        if cut == 0 {
            return Ok(base);
        }
        let insert_at = cut - 1;
        out[..insert_at].copy_from_slice(&desc[..insert_at]);
        out[insert_at..insert_at + suffix.len()].copy_from_slice(suffix);
        let tail = desc.len() - insert_at;
        out[insert_at + suffix.len()..insert_at + suffix.len() + tail]
            .copy_from_slice(&desc[insert_at..]);
        let total = desc.len() + suffix.len();
        match Note::new(Note::CAP, Note::TARGET, &out[..total]) {
            Ok(n) => Ok(n),
            Err(e) => Err(elf(e)),
        }
    }

    fn elf_symbol(&mut self, s: &Symbol) -> Result<ElfSymbol, Fault> {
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
            self.sections
                .get(&mut self.system, s.section as usize - 1)?
                .index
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
        Ok(e)
    }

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

    fn symver_name(&self, id: u32) -> u32 {
        let mut i = 0;
        while i < self.symver_rename_count {
            if self.symver_renames[i].0 == id {
                return self.symver_renames[i].1;
            }
            i += 1;
        }
        id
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

    #[allow(clippy::too_many_arguments)]
    fn write_sections(
        &mut self,
        output: &mut Output,
        writer: &mut Writer,
        strtab: &mut Strings,
        shstrtab: &mut Strings,
        n: [u64; 14],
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
            embed_name,
            embed_index,
        ] = n;
        let mut embed_summary = [0u8; 4096];
        let (embed_summary_len, embed_file_size) = if embed_index != 0 {
            self.build_embed_summary(&mut embed_summary)?
        } else {
            (0, 0)
        };
        let mut attributes = [0u8; ATTRIBUTES];
        let attributes_length = riscv_attributes(&self.target, &mut attributes);
        let mut i = 0;
        while i < self.sections.count {
            let si = self.sections.get(&mut self.system, i)?;
            if si.parent != i {
                i += 1;
                continue;
            }
            let all = self.relocations_of(i)?;
            let group = si.group;
            if group != NO_GROUP && self.first_in_group(i)? {
                let mut members = 0u64;
                let mut j = i;
                while j < self.sections.count {
                    let sj = self.sections.get(&mut self.system, j)?;
                    if sj.parent == j && sj.group == group {
                        members += 1;
                        if sj.rela != 0 {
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
            let size = si.total;
            let section = Section::new(si.name_str, si.kind, si.flags, size, si.align);
            if let Err(e) = writer.section(&mut self.system, &section) {
                return Err(elf(e));
            }
            if si.rela != 0 {
                let count = all;
                let grouped = if group != NO_GROUP { Flags::GROUP } else { 0 };
                let mut rela = Section::new(
                    si.rela_name_str,
                    SectionType::Rela,
                    Flags::new(Flags::INFO_LINK | grouped),
                    count * Relocation::size(bits) as u64,
                    word,
                );
                rela.entry_size = Relocation::size(bits) as u64;
                rela.link = symtab_index as u32;
                rela.info = si.index;
                if let Err(e) = writer.section(&mut self.system, &rela) {
                    return Err(elf(e));
                }
            }
            i += 1;
        }
        if embed_index != 0 {
            let embed_sec = Section::new(
                embed_name as u32,
                SectionType::Progbits,
                Flags::new(0),
                embed_summary_len as u64 + embed_file_size,
                1,
            );
            if let Err(e) = writer.section(&mut self.system, &embed_sec) {
                return Err(elf(e));
            }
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
            let si = self.sections.get(&mut self.system, i)?;
            if si.parent != i {
                i += 1;
                continue;
            }
            self.write_group(output, writer, i)?;
            let mut order = [0usize; MAX_SUBSECTIONS];
            let parts = self.children(i, &mut order)?;
            let index = si.index;
            if si.kind != SectionType::Nobits && si.total > 0 {
                if let Err(e) = writer.start(&mut self.system, output, index) {
                    return Err(elf(e));
                }
                let mut written = 0u64;
                let mut k = 0;
                while k < parts {
                    let c = order[k];
                    let sc = self.sections.get(&mut self.system, c)?;
                    let zeros = [0u8; 64];
                    while written < sc.base {
                        let gap = sc.base - written;
                        let z = if gap > 64 { 64 } else { gap as usize };
                        if let Err(e) = writer.bytes(&mut self.system, output, &zeros[..z]) {
                            return Err(elf(e));
                        }
                        written += z as u64;
                    }
                    let mut cid = sc.chunk_head;
                    let mut chunk = [0u8; 4096];
                    while cid != NONE {
                        let (next_cid, off, len) = self.sections.chunk(&mut self.system, cid)?;
                        let mut at = 0u64;
                        while at < len {
                            let want = if len - at > 4096 {
                                4096
                            } else {
                                (len - at) as usize
                            };
                            let got = self.sections.copy_bytes(
                                &mut self.system,
                                off + at,
                                &mut chunk[..want],
                            )?;
                            if got == 0 {
                                return Err(Fault::bare(b"C006", &[b"section bytes were lost"]));
                            }
                            if let Err(e) = writer.bytes(&mut self.system, output, &chunk[..got]) {
                                return Err(elf(e));
                            }
                            at += got as u64;
                            written += got as u64;
                        }
                        cid = next_cid;
                    }
                    k += 1;
                }
            }
            let rela = si.rela;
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
                    let sc = self.sections.get(&mut self.system, c)?;
                    let mut rid = sc.reloc_head;
                    while rid != NONE {
                        let (rec, next_rid) =
                            self.sections.relocation_next(&mut self.system, rid)?;
                        let symbol = if rec.section {
                            self.sections
                                .get(&mut self.system, rec.target as usize)?
                                .symbol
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
                        rid = next_rid;
                    }
                    k += 1;
                }
                if let Err(e) = writer.relocations(&mut self.system, output, &batch[..filled]) {
                    return Err(elf(e));
                }
            }
            i += 1;
        }
        if embed_index != 0 {
            if let Err(e) = writer.start(&mut self.system, output, embed_index as u32) {
                return Err(elf(e));
            }
            if embed_summary_len > 0
                && let Err(e) =
                    writer.bytes(&mut self.system, output, &embed_summary[..embed_summary_len])
            {
                return Err(elf(e));
            }
            let mut pbuf = [0u8; crate::assembler::PATH];
            let plen = self.embed_lisp_length;
            pbuf[..plen].copy_from_slice(&self.embed_lisp[..plen]);
            let f = match self.system.open(&pbuf[..plen], Access::Read) {
                Ok(fd) => fd,
                Err(_) => return Err(Fault::bare(b"C006", &[&pbuf[..plen]])),
            };
            let mut chunk = [0u8; 4096];
            loop {
                match self.system.read(f, &mut chunk) {
                    Ok(0) => break,
                    Ok(got) => {
                        if let Err(e) = writer.bytes(&mut self.system, output, &chunk[..got]) {
                            self.system.close(f);
                            return Err(elf(e));
                        }
                    }
                    Err(_) => {
                        self.system.close(f);
                        return Err(Fault::bare(b"C006", &[&pbuf[..plen]]));
                    }
                }
            }
            self.system.close(f);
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
            let si = self.sections.get(&mut self.system, i)?;
            if si.parent != i {
                i += 1;
                continue;
            }
            batch[filled] = ElfSymbol::new(0, Binding::Local, ElfSymbol::SECTION, si.index, 0);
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
                    batch[filled] = self.elf_symbol(&s)?;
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

    fn write_with(
        &mut self,
        output: &mut Output,
        strtab: &mut Strings,
        shstrtab: &mut Strings,
        bits: u32,
    ) -> Result<(), Fault> {
        self.apply_symvers()?;
        let mut index = 1u32;
        let mut mains = 0u32;
        let mut i = 0;
        while i < self.sections.count {
            let mut si = self.sections.get(&mut self.system, i)?;
            if si.parent == i {
                if si.group != NO_GROUP && self.first_in_group(i)? {
                    si.group_index = index;
                    index += 1;
                }
                si.index = index;
                index += 1;
                mains += 1;
                si.symbol = mains;
                if self.relocations_of(i)? > 0 {
                    si.rela = index;
                    index += 1;
                } else {
                    si.rela = 0;
                }
                self.sections.set(&mut self.system, i, &si)?;
            }
            i += 1;
        }
        i = 0;
        while i < self.sections.count {
            let mut si = self.sections.get(&mut self.system, i)?;
            let p = si.parent;
            if p != i {
                let sp = self.sections.get(&mut self.system, p)?;
                si.index = sp.index;
                si.symbol = sp.symbol;
                si.rela = sp.rela;
                self.sections.set(&mut self.system, i, &si)?;
            }
            i += 1;
        }
        let has_embed = self.embed_lisp_length > 0;
        let embed_index = if has_embed {
            let idx = index;
            index += 1;
            idx
        } else {
            0
        };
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
                    let name_id = self.symver_name(id);
                    let n = self.text(name_id, &mut t);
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
        i = 0;
        while i < self.sections.count {
            let mut si = self.sections.get(&mut self.system, i)?;
            if si.parent != i {
                i += 1;
                continue;
            }
            let mut n = [0u8; SECTION_NAME];
            let len = self.sections.name(&mut self.system, &si, &mut n)?;
            si.name_str = add(self, shstrtab, &n[..len])?;
            if si.rela != 0 {
                let mut r = [0u8; SECTION_NAME + 5];
                r[..5].copy_from_slice(b".rela");
                r[5..5 + len].copy_from_slice(&n[..len]);
                si.rela_name_str = add(self, shstrtab, &r[..5 + len])?;
            }
            self.sections.set(&mut self.system, i, &si)?;
            i += 1;
        }
        let group_name = add(self, shstrtab, b".group")?;
        let embed_name = if has_embed {
            add(self, shstrtab, b".cap.lisp")?
        } else {
            0
        };
        let note_name = add(self, shstrtab, Note::SECTION)?;
        let attributes_name = add(self, shstrtab, b".riscv.attributes")?;
        let symtab_name = add(self, shstrtab, b".symtab")?;
        let strtab_name = add(self, shstrtab, b".strtab")?;
        let shstrtab_name = add(self, shstrtab, b".shstrtab")?;
        let note = self.build_target_note()?;
        let mut header = Header::new(bits, Header::RELOCATABLE);
        header.flags = Header::target_flags(&self.target);
        if self.flavour == Flavour::Y && self.rvy_profile == RvyProfile::V1_0 {
            header.flags |= self.rvy_profile.elf_flag();
        }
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
                embed_name as u64,
                embed_index as u64,
            ],
            &note,
        );
        writer.discard(&mut self.system);
        r
    }
}

impl Assembler {
    fn children(&mut self, i: usize, out: &mut [usize; MAX_SUBSECTIONS]) -> Result<usize, Fault> {
        let mut n = 0;
        let mut last: Option<(u64, i64)> = None;
        loop {
            let mut best: Option<(usize, u64, i64)> = None;
            let mut k = i as u32;
            while k != NONE {
                let e = self.sections.get(&mut self.system, k as usize)?;
                let key = (e.base, e.sub);
                let after = match last {
                    Some(l) => key > l,
                    None => true,
                };
                if after {
                    let better = match best {
                        Some((_, bb, bs)) => key < (bb, bs),
                        None => true,
                    };
                    if better {
                        best = Some((k as usize, e.base, e.sub));
                    }
                }
                k = e.next_child;
            }
            match best {
                Some((b, bb, bs)) => {
                    if n >= MAX_SUBSECTIONS {
                        return Err(Fault::bare(b"R010", &[b"too many subsections"]));
                    }
                    out[n] = b;
                    n += 1;
                    last = Some((bb, bs));
                }
                None => return Ok(n),
            }
        }
    }

    fn first_in_group(&mut self, i: usize) -> Result<bool, Fault> {
        let group = self.sections.get(&mut self.system, i)?.group;
        let mut j = 0;
        while j < i {
            let sj = self.sections.get(&mut self.system, j)?;
            if sj.parent == j && sj.group == group {
                return Ok(false);
            }
            j += 1;
        }
        Ok(true)
    }

    fn relocations_of(&mut self, i: usize) -> Result<u64, Fault> {
        let mut n = 0;
        let mut k = i as u32;
        while k != NONE {
            let sk = self.sections.get(&mut self.system, k as usize)?;
            n += sk.relocation_count();
            k = sk.next_child;
        }
        Ok(n)
    }

    fn write_group(
        &mut self,
        output: &mut Output,
        writer: &mut Writer,
        i: usize,
    ) -> Result<(), Fault> {
        let si = self.sections.get(&mut self.system, i)?;
        let group = si.group;
        if group == NO_GROUP || !self.first_in_group(i)? {
            return Ok(());
        }
        let at = si.group_index;
        let first: u32 = if si.comdat { 1 } else { 0 };
        if let Err(e) = writer.start(&mut self.system, output, at) {
            return Err(elf(e));
        }
        if let Err(e) = writer.bytes(&mut self.system, output, &first.to_le_bytes()) {
            return Err(elf(e));
        }
        let mut j = i;
        while j < self.sections.count {
            let sj = self.sections.get(&mut self.system, j)?;
            if sj.parent == j && sj.group == group {
                let idx = sj.index;
                let rela = sj.rela;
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
}

fn add(a: &mut Assembler, strings: &mut Strings, name: &[u8]) -> Result<u32, Fault> {
    match strings.add(&mut a.system, name) {
        Ok(o) => Ok(o),
        Err(e) => Err(elf(e)),
    }
}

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

fn put(bytes: &[u8], arch: &mut [u8; 768], a: &mut usize) {
    let k = bytes.len().min(arch.len() - *a);
    arch[*a..*a + k].copy_from_slice(&bytes[..k]);
    *a += k;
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

fn version_of(name: &[u8]) -> &'static [u8] {
    match name {
        b"i" | b"a" => b"2p1",
        b"f" | b"d" | b"q" => b"2p2",
        b"e" | b"m" | b"c" | b"zicsr" | b"zifencei" => b"2p0",
        b"y" => b"0p9",
        _ => b"1p0",
    }
}
