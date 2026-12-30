// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod sink;

use cap_common::window::output::Output;
use cap_common_elf::binding::Binding;
use cap_common_elf::flags::Flags;
use cap_common_elf::header::Header;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::relocation_type::RelocationType;
use cap_common_elf::section::Section as ElfSection;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::symbol::Symbol;
use cap_common_elf::writer::Writer;
pub use sink::Sink;
use crate::dynamic::{Dynamic, resolver};
use crate::image::Image;
use crate::linker::{Linker, NONE, Stop};
use crate::part::{COMMONS, RESOLVER};
use crate::placement::elf_hash;
use crate::relocator::Relocator;
use crate::section::{
    DYNAMIC, DYNSTR, DYNSYM, EH_FRAME_HDR, GNU_VERDEF, GNU_VERNEED, GNU_VERSYM, GOT, GOT_PLT, HASH,
    INPUTS, INTERP, PLT, RELA_DYN, RELA_PLT,
};
use crate::slots::{PROCEDURE, Slots};

impl Linker {
    fn contents(
        &mut self,
        sink: &mut Sink,
        slots: &mut Slots,
        dynamic: &mut Dynamic,
        relocator: &mut Relocator,
        id: u32,
    ) -> Result<(), Stop> {
        let s = self.section(id)?;
        let bits = self.bits;
        let word = bits as u64 / 8;
        match s.synthetic {
            INPUTS => {
                let mut written = 0u64;
                let mut index = s.first;
                let mut failed = false;
                while index != NONE {
                    let p = self.part(index)?;
                    self.zeros(sink, p.at - written)?;
                    written = p.at;
                    if p.synthetic == RESOLVER {
                        self.emit(sink, &resolver(bits))?;
                    } else if p.synthetic == crate::part::COMPARTMENT_HEADER {
                        let h = self.compartment_header()?;
                        self.emit(sink, &h)?;
                    } else if p.synthetic == crate::firmware::HEAD
                        || p.synthetic == crate::firmware::TAIL
                        || p.synthetic == crate::firmware::THREADS_TABLE
                    {
                        let mut b = [0u8; crate::firmware::BYTES];
                        let n = self.firmware_bytes(p.synthetic, &mut b)?;
                        if n as u64 != p.size {
                            return Err(self
                                .error(b"C006", &[b"internal: the loader metadata changed size"]));
                        }
                        self.emit(sink, &b[..n])?;
                    } else if crate::millicode::is_millicode_synthetic(p.synthetic) {
                        let mut b = [0u8; 64];
                        let n = crate::millicode::stub_bytes(self, p.synthetic, &mut b);
                        self.emit(sink, &b[..n])?;
                    } else if p.synthetic == crate::merge::MERGED_RODATA {
                        let mut chunk = [0u8; 1024];
                        let mut at = 0u64;
                        while at < p.size {
                            let want = if p.size - at > 1024 {
                                1024
                            } else {
                                (p.size - at) as usize
                            };
                            let got = match self
                                .merged
                                .bytes
                                .copy(&mut self.system, at, &mut chunk[..want])
                            {
                                Ok(n) => n,
                                Err(_) => return Err(self.window()),
                            };
                            if got == 0 {
                                break;
                            }
                            self.emit(sink, &chunk[..got])?;
                            at += got as u64;
                        }
                    } else if p.synthetic == COMMONS
                        || p.kind == SectionType::Nobits.number()
                        || p.object == NONE
                    {
                        self.zeros(sink, p.size)?;
                    } else {
                        let o = self.object(p.object)?;
                        relocator.load(self, &o, &p)?;
                        let base = s.address + p.at;
                        relocator.part = index;
                        if relocator.run(self, slots, &o, &p, base).is_err() {
                            failed = true;
                        }
                        self.emit_relaxed(sink, relocator, index)?;
                    }
                    written += p.size - self.shift(index, p.size)?;
                    index = p.next;
                }
                if failed {
                    return Err(Stop);
                }
                self.zeros(sink, s.size - written)
            }
            crate::section::CAP_RELOCS => {
                let mut i = 0;
                while i < slots.entries.table.length() {
                    let e = slots.entries.get(self, i)?;
                    i += 1;
                    let mut b = [0u8; 40];
                    let mut k = 0;
                    while k < 5 {
                        cap_common_elf::field::Field::set(
                            &mut b,
                            k * word as usize,
                            word as usize,
                            e[k],
                        );
                        k += 1;
                    }
                    self.emit(sink, &b[..5 * word as usize])?;
                }
                Ok(())
            }
            GOT => {
                self.got_bytes(slots, relocator)?;
                self.emit_window(sink, relocator)
            }
            PLT => {
                let mut i = 0;
                while i < slots.plt {
                    let entry = self.plt_entry(i)?;
                    self.emit(sink, &entry)?;
                    i += 1;
                }
                Ok(())
            }
            GOT_PLT => {
                let entry_size = if slots.capability { 16 } else { word };
                self.zeros(sink, 2 * entry_size)?;
                let mut words = [0u64; 1];
                let mut i = 0;
                while i < slots.table.length() as u32 {
                    let slot = slots.get(self, i)?;
                    i += 1;
                    if slot.kind != PROCEDURE {
                        continue;
                    }
                    words[0] = self.got_plt_word(&slot)?;
                    let mut b = [0u8; 16];
                    cap_common_elf::field::Field::set(&mut b, 0, word as usize, words[0]);
                    self.emit(sink, &b[..entry_size as usize])?;
                }
                Ok(())
            }
            RELA_DYN | RELA_PLT => {
                let plt = s.synthetic == RELA_PLT;
                let count = if plt {
                    dynamic.plt.length()
                } else {
                    dynamic.relocations.length()
                };
                let size = Relocation::size(bits) as u64;
                if count * size != s.size {
                    return Err(self.error(
                        b"C006",
                        &[b"internal: the dynamic relocations differ from their count"],
                    ));
                }
                let mut i = 0;
                while i < count {
                    let r = dynamic.get(self, plt, i)?;
                    let mut b = [0u8; 24];
                    let n = match r.write(bits, &mut b) {
                        Ok(n) => n,
                        Err(e) => return Err(self.failed(e, b"a dynamic relocation")),
                    };
                    self.emit(sink, &b[..n])?;
                    i += 1;
                }
                Ok(())
            }
            DYNSYM => {
                let size = Symbol::size(bits);
                let mut b = [0u8; 24];
                let null = Symbol::new(0, Binding::Local, 0, 0, 0);
                let n = match null.write(bits, &mut b) {
                    Ok(n) => n,
                    Err(e) => return Err(self.failed(e, b".dynsym")),
                };
                self.emit(sink, &b[..n])?;
                let mut id = 0;
                while id < self.symbols.length() {
                    let g = self.global(id)?;
                    id += 1;
                    if g.flags & crate::symbols::DYNAMIC == 0 {
                        continue;
                    }
                    let sym = self.global_symbol(id - 1, g.dynstr_at)?;
                    match sym.write(bits, &mut b) {
                        Ok(_) => {}
                        Err(e) => return Err(self.failed(e, b".dynsym")),
                    }
                    self.emit(sink, &b[..size])?;
                }
                Ok(())
            }
            DYNSTR => {
                let mut chunk = [0u8; 1024];
                let mut at = 0u64;
                while at < self.layout.dynstr_table.length() {
                    let n = match self
                        .layout
                        .dynstr_table
                        .copy(&mut self.system, at, &mut chunk)
                    {
                        Ok(n) => n,
                        Err(e) => return Err(self.failed(e, b".dynstr")),
                    };
                    if n == 0 {
                        break;
                    }
                    self.emit(sink, &chunk[..n])?;
                    at += n as u64;
                }
                Ok(())
            }
            HASH => self.hash(sink, relocator),
            crate::section::BUILD_ID => {
                let mut b = [0u8; 36];
                cap_common_elf::field::Field::set(&mut b, 0, 4, 4);
                cap_common_elf::field::Field::set(&mut b, 4, 4, 20);
                cap_common_elf::field::Field::set(&mut b, 8, 4, 3);
                b[12..15].copy_from_slice(b"GNU");
                self.emit(sink, &b)
            }
            INTERP => {
                let mut buf = [0u8; crate::options::PATH + 1];
                let n = self.options.dynamic_linker_length;
                buf[..n].copy_from_slice(&self.options.dynamic_linker[..n]);
                buf[n] = 0;
                self.emit(sink, &buf[..n + 1])
            }
            EH_FRAME_HDR => self.emit_eh_frame_hdr(sink, slots, relocator, &s),
            GNU_VERSYM => self.emit_versym(sink),
            GNU_VERDEF => self.emit_verdef(sink),
            GNU_VERNEED => self.emit_verneed(sink),
            DYNAMIC => {
                let mut entries = [(0u64, 0u64); 84];
                let n = self.dynamic_entries(dynamic, &mut entries)?;
                let mut i = 0;
                while i < self.layout.dynamic_entries as usize {
                    let (tag, value) = if i < n { entries[i] } else { (0, 0) };
                    let mut b = [0u8; 16];
                    cap_common_elf::field::Field::set(&mut b, 0, word as usize, tag);
                    cap_common_elf::field::Field::set(&mut b, word as usize, word as usize, value);
                    self.emit(sink, &b[..2 * word as usize])?;
                    i += 1;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn copy_strings(&mut self, sink: &mut Sink, which: u32) -> Result<(), Stop> {
        let mut chunk = [0u8; 1024];
        let mut at = 0u64;
        loop {
            let length = if which == 0 {
                self.layout.strtab.length()
            } else {
                self.layout.shstrtab.length()
            };
            if at >= length {
                return Ok(());
            }
            let got = if which == 0 {
                self.layout.strtab.copy(&mut self.system, at, &mut chunk)
            } else {
                self.layout.shstrtab.copy(&mut self.system, at, &mut chunk)
            };
            let n = match got {
                Ok(n) => n,
                Err(e) => return Err(self.failed(e, b"a string table")),
            };
            if n == 0 {
                return Ok(());
            }
            self.emit(sink, &chunk[..n])?;
            at += n as u64;
        }
    }

    fn declare(&mut self, w: &mut Writer, names: &[u32; 3]) -> Result<(), Stop> {
        let image = self.options.image;
        let bits = self.bits;
        let word = bits as u64 / 8;
        let count = self.layout.order.length();
        let mut k = 0;
        while k < count {
            let id = self.get_order(k)?;
            k += 1;
            let s = self.section(id)?;
            let mut e = ElfSection::new(
                s.name,
                SectionType::from_number(s.kind),
                Flags::new(s.flags),
                s.size,
                s.align,
            );
            e.address = s.address;
            e.entry_size = s.entry_size;
            if s.alloc() && image != Image::Relocatable {
                e.offset = s.offset;
            }
            match s.synthetic {
                DYNSYM => {
                    e.link = self.index_of(self.layout.dynstr)?;
                    e.info = 1;
                }
                HASH | RELA_DYN | GNU_VERSYM => e.link = self.index_of(self.layout.dynsym)?,
                GNU_VERDEF => {
                    e.link = self.index_of(self.layout.dynstr)?;
                    e.info = self.versioning.verdef_count;
                }
                GNU_VERNEED => {
                    e.link = self.index_of(self.layout.dynstr)?;
                    e.info = self.versioning.verneed_file_count;
                }
                RELA_PLT => {
                    e.link = self.index_of(self.layout.dynsym)?;
                    e.info = self.index_of(self.layout.got_plt)?;
                }
                DYNAMIC => e.link = self.index_of(self.layout.dynstr)?,
                _ => {}
            }
            if let Err(err) = w.section(&mut self.system, &e) {
                return Err(self.failed(err, b"the layout"));
            }
        }
        let rela = Relocation::size(bits) as u64;
        if image == Image::Relocatable {
            k = 0;
            while k < count {
                let id = self.get_order(k)?;
                k += 1;
                let s = self.section(id)?;
                if s.relocations == 0 {
                    continue;
                }
                let mut e = ElfSection::new(
                    s.rela_name,
                    SectionType::Rela,
                    Flags::new(Flags::INFO_LINK),
                    s.relocations * rela,
                    word,
                );
                e.entry_size = rela;
                e.link = self.layout.symtab_index;
                e.info = s.index;
                if let Err(err) = w.section(&mut self.system, &e) {
                    return Err(self.failed(err, b"the layout"));
                }
            }
        }
        if self.layout.symtab_index != 0 {
            let size = Symbol::size(bits) as u64;
            let mut e = ElfSection::new(
                names[0],
                SectionType::Symtab,
                Flags::new(0),
                self.layout.symtab_count as u64 * size,
                word,
            );
            e.entry_size = size;
            e.link = self.layout.strtab_index;
            e.info = self.layout.symtab_locals;
            if let Err(err) = w.section(&mut self.system, &e) {
                return Err(self.failed(err, b"the layout"));
            }
            let e = ElfSection::new(
                names[1],
                SectionType::Strtab,
                Flags::new(0),
                self.layout.strtab.length(),
                1,
            );
            if let Err(err) = w.section(&mut self.system, &e) {
                return Err(self.failed(err, b"the layout"));
            }
        }
        let e = ElfSection::new(
            names[2],
            SectionType::Strtab,
            Flags::new(0),
            self.layout.shstrtab.length(),
            1,
        );
        if let Err(err) = w.section(&mut self.system, &e) {
            return Err(self.failed(err, b"the layout"));
        }
        Ok(())
    }

    fn emit(&mut self, sink: &mut Sink, data: &[u8]) -> Result<(), Stop> {
        match sink.writer.as_mut() {
            Some(w) => match w.bytes(&mut self.system, &mut sink.output, data) {
                Ok(()) => Ok(()),
                Err(e) => Err(self.failed(e, b"the output")),
            },
            None => match sink.output.write(&mut self.system, data) {
                Ok(()) => {
                    sink.written += data.len() as u64;
                    Ok(())
                }
                Err(_) => Err(self.error(b"C006", &[b"the output could not be written"])),
            },
        }
    }

    pub(crate) fn emit_bytes(&mut self, sink: &mut Sink, data: &[u8]) -> Result<(), Stop> {
        self.emit(sink, data)
    }

    fn emit_eh_frame_hdr(
        &mut self,
        sink: &mut Sink,
        slots: &mut Slots,
        relocator: &mut Relocator,
        hdr_sec: &crate::section::Section,
    ) -> Result<(), Stop> {
        let eh_id = match self.section_names.find(&mut self.system, b".eh_frame") {
            Ok(Some(found)) => found.index,
            _ => return self.zeros(sink, hdr_sec.size),
        };
        let eh_sec = self.section(eh_id)?;
        let mut entries = [cap_common_elf::eh_frame::HdrEntry {
            initial_loc: 0,
            fde_address: 0,
        }; 1024];
        let mut count = 0usize;
        let mut index = eh_sec.first;
        while index != NONE {
            let p = self.part(index)?;
            let next = p.next;
            if p.object != NONE && p.size >= 8 {
                let o = self.object(p.object)?;
                relocator.load(self, &o, &p)?;
                let base = eh_sec.address + p.at;
                relocator.part = index;
                let _ = relocator.run(self, slots, &o, &p, base);
                let length = relocator.bytes.length();
                let mut pos = 0u64;
                while pos + 8 <= length {
                    let mut rec = [0u8; 12];
                    let want = if pos + 12 <= length { 12 } else { 8 };
                    let got = match relocator
                        .bytes
                        .copy(&mut self.system, pos, &mut rec[..want])
                    {
                        Ok(n) => n,
                        Err(_) => return Err(self.window()),
                    };
                    if got < 8 {
                        break;
                    }
                    let len = cap_common_elf::field::Field::get32(&rec, 0) as u64;
                    if len == 0 || pos + 4 + len > length {
                        break;
                    }
                    let cie_ptr = cap_common_elf::field::Field::get32(&rec, 4);
                    if cie_ptr != 0 && got >= 12 && count < entries.len() {
                        let pc_rel = cap_common_elf::field::Field::get32(&rec, 8) as i32 as i64;
                        let fde_vaddr = base + pos;
                        let pc_loc = (fde_vaddr + 8).wrapping_add(pc_rel as u64);
                        entries[count] = cap_common_elf::eh_frame::HdrEntry {
                            initial_loc: pc_loc,
                            fde_address: fde_vaddr,
                        };
                        count += 1;
                    }
                    pos += 4 + len;
                }
            }
            index = next;
        }
        let mut i = 1;
        while i < count {
            let key = entries[i];
            let mut j = i;
            while j > 0 && entries[j - 1].initial_loc > key.initial_loc {
                entries[j] = entries[j - 1];
                j -= 1;
            }
            entries[j] = key;
            i += 1;
        }
        let mut head = [0u8; 12];
        head[0] = 1;
        head[1] = cap_common_elf::eh_frame::PE_PCREL_SDATA4;
        head[2] = cap_common_elf::eh_frame::PE_UDATA4;
        head[3] = cap_common_elf::eh_frame::PE_DATAREL_SDATA4;
        let eh_ptr_rel = eh_sec.address.wrapping_sub(hdr_sec.address + 4) as i64 as i32;
        cap_common_elf::field::Field::put32(&mut head, 4, eh_ptr_rel as u32);
        cap_common_elf::field::Field::put32(&mut head, 8, count as u32);
        self.emit(sink, &head)?;
        let mut written = 12u64;
        let mut k = 0;
        while k < count && written + 8 <= hdr_sec.size {
            let mut pair = [0u8; 8];
            let loc_rel = entries[k].initial_loc.wrapping_sub(hdr_sec.address) as i64 as i32;
            let fde_rel = entries[k].fde_address.wrapping_sub(hdr_sec.address) as i64 as i32;
            cap_common_elf::field::Field::put32(&mut pair, 0, loc_rel as u32);
            cap_common_elf::field::Field::put32(&mut pair, 4, fde_rel as u32);
            self.emit(sink, &pair)?;
            written += 8;
            k += 1;
        }
        if hdr_sec.size > written {
            self.zeros(sink, hdr_sec.size - written)?;
        }
        Ok(())
    }

    fn emit_range(
        &mut self,
        sink: &mut Sink,
        relocator: &mut Relocator,
        from: u64,
        to: u64,
    ) -> Result<(), Stop> {
        let mut chunk = [0u8; 4096];
        let mut at = from;
        while at < to {
            let want = if to - at < 4096 {
                (to - at) as usize
            } else {
                4096
            };
            let n = match relocator
                .bytes
                .copy(&mut self.system, at, &mut chunk[..want])
            {
                Ok(n) => n,
                Err(_) => return Err(self.window()),
            };
            if n == 0 {
                return Err(self.window());
            }
            self.emit(sink, &chunk[..n])?;
            at += n as u64;
        }
        Ok(())
    }

    fn emit_relaxed(
        &mut self,
        sink: &mut Sink,
        relocator: &mut Relocator,
        part: u32,
    ) -> Result<(), Stop> {
        let (first, count) = self.part_records(part)?;
        if count == 0 {
            return self.emit_window(sink, relocator);
        }
        let length = relocator.bytes.length();
        let mut at = 0u64;
        let mut i = 0;
        while i < count {
            let r = self.relaxation(first + i)?;
            i += 1;
            if r.count == 0 {
                continue;
            }
            self.emit_range(sink, relocator, at, r.start)?;
            at = r.start + r.count as u64;
        }
        self.emit_range(sink, relocator, at, length)
    }

    fn emit_window(&mut self, sink: &mut Sink, relocator: &mut Relocator) -> Result<(), Stop> {
        let mut chunk = [0u8; 4096];
        let mut at = 0u64;
        let length = relocator.bytes.length();
        while at < length {
            let n = match relocator.bytes.copy(&mut self.system, at, &mut chunk) {
                Ok(n) => n,
                Err(_) => return Err(self.window()),
            };
            if n == 0 {
                return Err(self.window());
            }
            self.emit(sink, &chunk[..n])?;
            at += n as u64;
        }
        Ok(())
    }

    fn get32(&mut self, relocator: &mut Relocator, index: u64) -> Result<u32, Stop> {
        let mut v = 0u32;
        let mut i = 0;
        while i < 4 {
            match relocator.bytes.get(&mut self.system, 4 * index + i) {
                Ok(b) => v |= (b as u32) << (8 * i),
                Err(_) => return Err(self.window()),
            }
            i += 1;
        }
        Ok(v)
    }

    fn hash(&mut self, sink: &mut Sink, relocator: &mut Relocator) -> Result<(), Stop> {
        let buckets = self.layout.buckets as u64;
        let count = self.layout.dynsym_count as u64;
        relocator.bytes.clear();
        let zero = [0u8; 4];
        let mut i = 0;
        while i < 2 + buckets + count {
            if relocator.bytes.add(&mut self.system, &zero).is_err() {
                return Err(self.window());
            }
            i += 1;
        }
        self.put32(relocator, 0, buckets as u32)?;
        self.put32(relocator, 1, count as u32)?;
        let mut id = 0;
        while id < self.symbols.length() {
            let g = self.global(id)?;
            id += 1;
            if g.flags & crate::symbols::DYNAMIC == 0 {
                continue;
            }
            let mut name = [0u8; crate::linker::NAME];
            let n = self.symbols.name(&mut self.system, id - 1, &mut name);
            let dyn_name = crate::versioning::base_name(&name[..n]);
            let bucket = (elf_hash(dyn_name) as u64) % buckets;
            let head = self.get32(relocator, 2 + bucket)?;
            self.put32(relocator, 2 + buckets + g.dynsym as u64, head)?;
            self.put32(relocator, 2 + bucket, g.dynsym)?;
        }
        self.emit_window(sink, relocator)
    }

    fn index_of(&mut self, id: u32) -> Result<u32, Stop> {
        if id == NONE {
            return Ok(0);
        }
        Ok(self.section(id)?.index)
    }

    fn partial_relocations(
        &mut self,
        sink: &mut Sink,
        s: &crate::section::Section,
    ) -> Result<(), Stop> {
        let bits = self.bits;
        let mut index = s.first;
        while index != NONE {
            let p = self.part(index)?;
            index = p.next;
            if p.relocations == 0 || p.object == NONE {
                continue;
            }
            let o = self.object(p.object)?;
            let reader = self.reader(&o)?;
            let table = self.elf_section(&o, &reader, p.rela)?;
            let symtab = self.elf_section(&o, &reader, o.symtab)?;
            let mut batch = [Relocation::new(0, 0, RelocationType::None, 0); 32];
            let mut first = 0u64;
            loop {
                let n = self.elf_relocations(&o, &reader, &table, first, &mut batch)?;
                if n == 0 {
                    break;
                }
                let mut k = 0;
                while k < n {
                    let mut r = batch[k];
                    k += 1;
                    r.offset += p.at;
                    if r.symbol != 0 && r.symbol < o.symbol_count {
                        let (global, out) = self.mapped(&o, r.symbol)?;
                        if global != NONE {
                            r.symbol = self.global(global)?.symtab;
                        } else if out != 0 {
                            r.symbol = out;
                        } else {
                            let mut one = [Symbol::new(0, Binding::Local, 0, 0, 0); 1];
                            self.elf_symbols(&o, &reader, &symtab, r.symbol as u64, &mut one)?;
                            let sec = one[0].section;
                            if sec == 0 || sec >= o.section_count {
                                r.symbol = 0;
                            } else {
                                let q = self.part(o.parts as u32 + sec)?;
                                if q.output == NONE {
                                    r.symbol = 0;
                                } else {
                                    let out = self.section(q.output)?;
                                    r.symbol = out.symbol;
                                    r.addend = r
                                        .addend
                                        .wrapping_add(q.at as i64)
                                        .wrapping_add(one[0].value as i64);
                                }
                            }
                        }
                    }
                    let mut b = [0u8; 24];
                    let m = match r.write(bits, &mut b) {
                        Ok(m) => m,
                        Err(e) => return Err(self.failed(e, b"a relocation")),
                    };
                    self.emit(sink, &b[..m])?;
                }
                first += n as u64;
            }
        }
        Ok(())
    }

    fn put32(&mut self, relocator: &mut Relocator, index: u64, value: u32) -> Result<(), Stop> {
        let mut i = 0;
        while i < 4 {
            let b = (value >> (8 * i)) as u8;
            if relocator
                .bytes
                .set(&mut self.system, 4 * index + i, b)
                .is_err()
            {
                return Err(self.window());
            }
            i += 1;
        }
        Ok(())
    }

    fn put_symbol(&mut self, sink: &mut Sink, s: &Symbol, b: &mut [u8; 24]) -> Result<(), Stop> {
        let n = match s.write(self.bits, b) {
            Ok(n) => n,
            Err(e) => return Err(self.failed(e, b".symtab")),
        };
        self.emit(sink, &b[..n])
    }

    fn start(&mut self, sink: &mut Sink, index: u32) -> Result<(), Stop> {
        match sink.writer.as_mut() {
            Some(w) => match w.start(&mut self.system, &mut sink.output, index) {
                Ok(()) => Ok(()),
                Err(e) => Err(self.failed(e, b"the output")),
            },
            None => Ok(()),
        }
    }

    fn symbol_table(&mut self, sink: &mut Sink) -> Result<(), Stop> {
        let image = self.options.image;
        let mut b = [0u8; 24];
        let mut put = Symbol::new(0, Binding::Local, 0, 0, 0);
        self.put_symbol(sink, &put, &mut b)?;
        if image == Image::Relocatable {
            let count = self.layout.order.length();
            let mut k = 0;
            while k < count {
                let id = self.get_order(k)?;
                k += 1;
                let s = self.section(id)?;
                put = Symbol::new(0, Binding::Local, Symbol::SECTION, s.index, 0);
                self.put_symbol(sink, &put, &mut b)?;
            }
        }
        let objects = self.objects.length() as u32;
        let mut index = 0;
        while index < objects {
            let o = self.object(index)?;
            index += 1;
            if o.out_count == 0 {
                continue;
            }
            let reader = self.reader(&o)?;
            let table = self.elf_section(&o, &reader, o.symtab)?;
            let mut batch = [Symbol::new(0, Binding::Local, 0, 0, 0); 32];
            let mut first = 1u64;
            while first < o.locals as u64 {
                let want = if o.locals as u64 - first < 32 {
                    (o.locals as u64 - first) as usize
                } else {
                    32
                };
                let n = self.elf_symbols(&o, &reader, &table, first, &mut batch[..want])?;
                if n == 0 {
                    break;
                }
                let mut k = 0;
                while k < n {
                    let s = batch[k];
                    let i = (first + k as u64) as u32;
                    k += 1;
                    let (_, out) = self.mapped(&o, i)?;
                    if out == 0 || s.binding != Binding::Local {
                        continue;
                    }
                    let name = self.mapped_name(&o, i)?;
                    let mut sym = s;
                    sym.name = name;
                    if s.section == Symbol::UNDEFINED {
                        sym.value = 0;
                    } else if s.section != Symbol::ABSOLUTE {
                        let part = o.parts as u32 + s.section;
                        let p = self.part(part)?;
                        let section = self.section(p.output)?;
                        sym.section = section.index;
                        sym.value = self.local_address(&o, &s)?;
                        sym.size = self.relaxed_size(part, s.value, s.size)?;
                    }
                    self.put_symbol(sink, &sym, &mut b)?;
                }
                first += n as u64;
            }
        }
        let mut pass = 0;
        while pass < 2 {
            let mut id = 0;
            while id < self.symbols.length() {
                let g = self.global(id)?;
                id += 1;
                if g.symtab == 0 || self.compartment_local(id - 1)? != (pass == 0) {
                    continue;
                }
                let sym = self.global_symbol(id - 1, g.name_at)?;
                self.put_symbol(sink, &sym, &mut b)?;
            }
            pass += 1;
        }
        Ok(())
    }

    pub fn write(
        &mut self,
        output: Output,
        slots: &mut Slots,
        dynamic: &mut Dynamic,
    ) -> Result<Output, Stop> {
        let mut relocator = Relocator::new(self)?;
        let mut sink = Sink {
            writer: None,
            output,
            written: 0,
        };
        let result = if self.options.image == Image::Raw {
            self.write_raw(&mut sink, slots, dynamic, &mut relocator)
        } else {
            self.write_elf(&mut sink, slots, dynamic, &mut relocator)
        };
        relocator.finish(self);
        if let Some(w) = sink.writer.as_mut() {
            w.discard(&mut self.system);
        }
        result?;
        Ok(sink.output)
    }

    fn write_elf(
        &mut self,
        sink: &mut Sink,
        slots: &mut Slots,
        dynamic: &mut Dynamic,
        relocator: &mut Relocator,
    ) -> Result<(), Stop> {
        let image = self.options.image;
        let bits = self.bits;
        let names = self.table_names()?;
        let kind = match image {
            Image::Relocatable => Header::RELOCATABLE,
            Image::Executable => Header::EXECUTABLE,
            _ => Header::SHARED,
        };
        let mut header = Header::new(bits, kind);
        header.flags = self.flags;
        header.entry = if image == Image::Relocatable {
            0
        } else {
            self.layout.entry
        };
        header.segment_count = self.layout.segment_count as u32;
        header.names = self.layout.shstrtab_index;
        let dir = self.dir();
        let mut w = match Writer::new(
            &mut self.system,
            &dir[..self.directory_length],
            self.pages,
            header,
        ) {
            Ok(w) => w,
            Err(e) => return Err(self.failed(e, b"the output")),
        };
        let result = self.declare(&mut w, &names);
        if let Err(stop) = result {
            w.discard(&mut self.system);
            return Err(stop);
        }
        let mut i = 0;
        while i < self.layout.segment_count {
            let seg = self.layout.segments[i];
            if let Err(e) = w.segment(&mut self.system, i as u32, &seg) {
                w.discard(&mut self.system);
                return Err(self.failed(e, b"a program header"));
            }
            i += 1;
        }
        if let Err(e) = w.header(&mut self.system, &mut sink.output) {
            w.discard(&mut self.system);
            return Err(self.failed(e, b"the output"));
        }
        sink.writer = Some(w);
        let count = self.layout.order.length();
        let mut failed = false;
        let mut k = 0;
        while k < count {
            let id = self.get_order(k)?;
            k += 1;
            let s = self.section(id)?;
            if s.nobits() || s.size == 0 {
                continue;
            }
            self.start(sink, s.index)?;
            if self.contents(sink, slots, dynamic, relocator, id).is_err() {
                failed = true;
                break;
            }
        }
        if failed {
            return Err(Stop);
        }
        if image == Image::Relocatable {
            k = 0;
            while k < count {
                let id = self.get_order(k)?;
                k += 1;
                let s = self.section(id)?;
                if s.relocations > 0 {
                    self.start(sink, s.rela)?;
                    self.partial_relocations(sink, &s)?;
                }
            }
        }
        if self.layout.symtab_index != 0 {
            self.start(sink, self.layout.symtab_index)?;
            self.symbol_table(sink)?;
            self.start(sink, self.layout.strtab_index)?;
            self.copy_strings(sink, 0)?;
        }
        self.start(sink, self.layout.shstrtab_index)?;
        self.copy_strings(sink, 1)?;
        match sink.writer.as_mut() {
            Some(w) => match w.finish(&mut self.system, &mut sink.output) {
                Ok(_) => Ok(()),
                Err(e) => Err(self.failed(e, b"the output")),
            },
            None => Ok(()),
        }
    }

    fn write_raw(
        &mut self,
        sink: &mut Sink,
        slots: &mut Slots,
        dynamic: &mut Dynamic,
        relocator: &mut Relocator,
    ) -> Result<(), Stop> {
        let count = self.layout.order.length();
        let mut low = u64::MAX;
        let mut k = 0;
        while k < count {
            let id = self.get_order(k)?;
            k += 1;
            let s = self.section(id)?;
            if s.alloc() && !s.nobits() && s.size > 0 && s.address < low {
                low = s.address;
            }
        }
        if low == u64::MAX {
            return Ok(());
        }
        let mut last = 0u64;
        let mut first = true;
        loop {
            let mut best = NONE;
            let mut best_address = u64::MAX;
            k = 0;
            while k < count {
                let id = self.get_order(k)?;
                k += 1;
                let s = self.section(id)?;
                if !s.alloc() || s.nobits() || s.size == 0 {
                    continue;
                }
                if (first || s.address > last) && s.address < best_address {
                    best = id;
                    best_address = s.address;
                }
            }
            if best == NONE {
                break;
            }
            let s = self.section(best)?;
            let at = s.address - low;
            if at < sink.written {
                return Err(self.error(b"K003", &[b"sections overlap in the raw image"]));
            }
            self.zeros(sink, at - sink.written)?;
            self.contents(sink, slots, dynamic, relocator, best)?;
            first = false;
            last = s.address;
        }
        Ok(())
    }

    fn zeros(&mut self, sink: &mut Sink, count: u64) -> Result<(), Stop> {
        let zeros = [0u8; 512];
        let mut left = count;
        while left > 0 {
            let n = if left < 512 { left as usize } else { 512 };
            self.emit(sink, &zeros[..n])?;
            left -= n as u64;
        }
        Ok(())
    }
}
