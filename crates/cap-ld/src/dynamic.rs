// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::window::store::Store;
use cap_common_elf::dynamic::Dynamic as Tag;
use cap_common_elf::field::Field;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::relocation_type::{Number, RelocationType};
use cap_common_elf::symbol::Symbol;
use cap_common_riscv::encoding::pack;
use crate::image::Image;
use crate::linker::{Linker, NONE, Stop};
use crate::object::Object;
use crate::part::Part;
use crate::relocator::{DTV, Relocator};
use crate::slots::{ADDRESS, DESCRIPTOR, GENERAL, INITIAL_EXEC, PROCEDURE, Slot, Slots, Target};
use crate::symbols::{IFUNC, UNDEFINED};
use crate::table::Family;

const DT_CHERI_CAPRELOCS: u64 = 0x7000_c000;
const DT_CHERI_CAPRELOCSSZ: u64 = 0x7000_c001;
const LY_T3_T3: u32 = 0x7b | (28 << 7) | (1 << 12) | (28 << 15);
const RECORD: usize = 24;

pub struct Dynamic {
    pub relocations: Store,
    pub plt: Store,
}

impl Dynamic {
    fn add(&mut self, linker: &mut Linker, plt: bool, r: Relocation) -> Result<(), Stop> {
        let mut b = [0u8; RECORD];
        if r.write(64, &mut b).is_err() {
            return Err(linker.window());
        }
        let table = if plt {
            &mut self.plt
        } else {
            &mut self.relocations
        };
        if table.add(&mut linker.system, &b).is_err() {
            return Err(linker.window());
        }
        Ok(())
    }

    pub fn finish(&mut self, linker: &mut Linker) {
        self.relocations.finish(&mut linker.system);
        self.plt.finish(&mut linker.system);
    }

    pub fn get(&mut self, linker: &mut Linker, plt: bool, index: u64) -> Result<Relocation, Stop> {
        let mut b = [0u8; RECORD];
        let table = if plt {
            &mut self.plt
        } else {
            &mut self.relocations
        };
        if table.get(&mut linker.system, index, &mut b).is_err() {
            return Err(linker.window());
        }
        Ok(Relocation::read(64, &b))
    }

    pub fn new(linker: &mut Linker) -> Result<Dynamic, Stop> {
        let dir = linker.dir();
        let d = &dir[..linker.directory_length];
        let relocations = match Store::new(&mut linker.system, d, RECORD, linker.pages) {
            Ok(s) => s,
            Err(_) => return Err(linker.window()),
        };
        let plt = match Store::new(&mut linker.system, d, RECORD, linker.pages) {
            Ok(s) => s,
            Err(_) => return Err(linker.window()),
        };
        Ok(Dynamic { relocations, plt })
    }
}

impl Linker {
    pub fn dynamic_entries(
        &mut self,
        dynamic: &Dynamic,
        out: &mut [(u64, u64); 84],
    ) -> Result<usize, Stop> {
        let rela = cap_common_elf::relocation::Relocation::size(self.bits) as u64;
        let mut n = 0;
        let mut needed_i = 0;
        while needed_i < self.layout.needed_count {
            out[n] = (Tag::NEEDED, self.layout.needed[needed_i] as u64);
            n += 1;
            needed_i += 1;
        }
        if self.versioning.soname_dynstr != 0 {
            out[n] = (Tag::SONAME, self.versioning.soname_dynstr as u64);
            n += 1;
        }
        let hash = self.section(self.layout.hash)?;
        let dynstr = self.section(self.layout.dynstr)?;
        let dynsym = self.section(self.layout.dynsym)?;
        let rela_dyn = self.section(self.layout.rela_dyn)?;
        out[n] = (Tag::HASH, hash.address);
        n += 1;
        out[n] = (Tag::STRTAB, dynstr.address);
        n += 1;
        out[n] = (Tag::SYMTAB, dynsym.address);
        n += 1;
        out[n] = (Tag::STRSZ, dynstr.size);
        n += 1;
        out[n] = (Tag::SYMENT, Symbol::size(self.bits) as u64);
        n += 1;
        out[n] = (Tag::RELA, rela_dyn.address);
        n += 1;
        out[n] = (Tag::RELASZ, dynamic.relocations.length() * rela);
        n += 1;
        out[n] = (Tag::RELAENT, rela);
        n += 1;
        if self.layout.versym != NONE {
            let vs = self.section(self.layout.versym)?;
            out[n] = (Tag::VERSYM, vs.address);
            n += 1;
        }
        if self.layout.verdef != NONE {
            let vd = self.section(self.layout.verdef)?;
            out[n] = (Tag::VERDEF, vd.address);
            n += 1;
            out[n] = (Tag::VERDEFNUM, self.versioning.verdef_count as u64);
            n += 1;
        }
        if self.layout.verneed != NONE {
            let vn = self.section(self.layout.verneed)?;
            out[n] = (Tag::VERNEED, vn.address);
            n += 1;
            out[n] = (Tag::VERNEEDNUM, self.versioning.verneed_file_count as u64);
            n += 1;
        }
        if self.layout.plt != NONE {
            let got_plt = self.section(self.layout.got_plt)?;
            let rela_plt = self.section(self.layout.rela_plt)?;
            out[n] = (Tag::PLTGOT, got_plt.address);
            n += 1;
            out[n] = (Tag::PLTRELSZ, dynamic.plt.length() * rela);
            n += 1;
            out[n] = (Tag::PLTREL, Tag::RELA);
            n += 1;
            out[n] = (Tag::JMPREL, rela_plt.address);
            n += 1;
        }
        if let Ok(Some(ia)) = self.section_names.find(&mut self.system, b".init_array") {
            let sec = self.section(ia.index)?;
            if sec.size > 0 {
                out[n] = (Tag::INIT_ARRAY, sec.address);
                n += 1;
                out[n] = (Tag::INIT_ARRAYSZ, sec.size);
                n += 1;
            }
        }
        if let Ok(Some(fa)) = self.section_names.find(&mut self.system, b".fini_array") {
            let sec = self.section(fa.index)?;
            if sec.size > 0 {
                out[n] = (Tag::FINI_ARRAY, sec.address);
                n += 1;
                out[n] = (Tag::FINI_ARRAYSZ, sec.size);
                n += 1;
            }
        }
        if self.capabilities()
            && let Ok(Some(cr)) = self.section_names.find(&mut self.system, b"__cap_relocs")
        {
            let sec = self.section(cr.index)?;
            if sec.size > 0 {
                out[n] = (DT_CHERI_CAPRELOCS, sec.address);
                n += 1;
                out[n] = (DT_CHERI_CAPRELOCSSZ, sec.size);
                n += 1;
            }
        }
        let shared = self.options.image == Image::Shared;
        let symbolic = shared && self.options.symbolic;
        let pie = self.options.image == Image::Pie;
        out[n] = (
            Tag::FLAGS,
            if symbolic {
                Tag::DF_SYMBOLIC | Tag::DF_BIND_NOW
            } else {
                Tag::DF_BIND_NOW
            },
        );
        n += 1;
        out[n] = (
            Tag::FLAGS_1,
            if pie {
                Tag::DF_1_NOW | Tag::DF_1_PIE
            } else {
                Tag::DF_1_NOW
            },
        );
        n += 1;
        if symbolic {
            out[n] = (Tag::SYMBOLIC, 0);
            n += 1;
        }
        out[n] = (Tag::NULL, 0);
        n += 1;
        Ok(n)
    }

    pub fn dynamic_relocations(
        &mut self,
        slots: &mut Slots,
        dynamic: &mut Dynamic,
    ) -> Result<(), Stop> {
        let image = self.options.image;
        if !self.has_dynamic() {
            return Ok(());
        }
        let shared = image == Image::Shared;
        let pic = image.dynamic();
        let word = self.bits as u64 / 8;
        let got = if self.layout.got != NONE {
            self.section(self.layout.got)?.address
        } else {
            0
        };
        let tls = self.layout.tls_start;
        let mut i = 0;
        while i < slots.table.length() {
            let slot = slots.get(self, i as u32)?;
            i += 1;
            let (target, o) = self.slot_target(&slot)?;
            let imported = self.imported(&target)?;
            let ifunc = self.ifunc(&target)?;
            let absolute = self.absolute(&target)?;
            let s = self.slot_symbol(&target, &o)?;
            let sym = self.dynsym_of(&target)?;
            let at = got + slot.at as u64 * word;
            match slot.kind {
                ADDRESS => {
                    if imported {
                        let kind = if slots.capability {
                            RelocationType::from_number(Number::CHERI_CAPABILITY_Y)
                        } else {
                            self.word_type()
                        };
                        let r = Relocation::new(at, sym, kind, 0);
                        dynamic.add(self, false, r)?;
                    } else if ifunc {
                        let r = Relocation::new(at, 0, RelocationType::Irelative, s as i64);
                        dynamic.add(self, false, r)?;
                    } else if pic && !absolute && !slots.capability {
                        let r = Relocation::new(at, 0, RelocationType::Relative, s as i64);
                        dynamic.add(self, false, r)?;
                    }
                }
                INITIAL_EXEC => {
                    if shared {
                        let (sym, addend) = if imported {
                            (sym, 0)
                        } else {
                            (0, s.wrapping_sub(tls) as i64)
                        };
                        let r =
                            Relocation::new(at, sym, self.tls_type(Number::TLS_TPREL32), addend);
                        dynamic.add(self, false, r)?;
                    }
                }
                GENERAL => {
                    if shared {
                        let module = if imported { sym } else { 0 };
                        let r = Relocation::new(at, module, self.tls_type(Number::TLS_DTPMOD32), 0);
                        dynamic.add(self, false, r)?;
                        if imported {
                            let r = Relocation::new(
                                at + word,
                                sym,
                                self.tls_type(Number::TLS_DTPREL32),
                                0,
                            );
                            dynamic.add(self, false, r)?;
                        }
                    }
                }
                DESCRIPTOR => {
                    if shared {
                        let (sym, addend) = if imported {
                            (sym, 0)
                        } else {
                            (0, s.wrapping_sub(tls) as i64)
                        };
                        let r = Relocation::new(at, sym, RelocationType::Tlsdesc, addend);
                        dynamic.add(self, false, r)?;
                    } else if pic {
                        let resolver = self.part_address(self.layout.resolver)?;
                        let r = Relocation::new(at, 0, RelocationType::Relative, resolver as i64);
                        dynamic.add(self, false, r)?;
                    }
                }
                PROCEDURE => {
                    let got_plt = self.section(self.layout.got_plt)?.address;
                    let entry_size = if slots.capability { 16 } else { word };
                    let place = got_plt + (2 + slot.at as u64) * entry_size;
                    let r = if ifunc && !imported {
                        Relocation::new(place, 0, RelocationType::Irelative, s as i64)
                    } else {
                        Relocation::new(place, sym, RelocationType::JumpSlot, 0)
                    };
                    dynamic.add(self, true, r)?;
                }
                _ => {}
            }
        }
        self.word_relocations(dynamic)
    }

    fn dynsym_of(&mut self, target: &Target) -> Result<u32, Stop> {
        if target.global == NONE {
            return Ok(0);
        }
        Ok(self.global(target.global)?.dynsym)
    }

    pub fn global_section(&mut self, id: u32) -> Result<u32, Stop> {
        let g = self.global(id)?;
        let part = match g.def {
            crate::symbols::IN_SECTION => {
                if g.object == NONE {
                    g.section
                } else {
                    let o = self.object(g.object)?;
                    if g.section >= o.section_count {
                        return Ok(Symbol::ABSOLUTE);
                    }
                    o.parts as u32 + g.section
                }
            }
            crate::symbols::COMMON => {
                if self.options.image == Image::Relocatable {
                    return Ok(Symbol::COMMON);
                }
                g.section
            }
            UNDEFINED => return Ok(Symbol::UNDEFINED),
            crate::symbols::LINKER if self.options.image == Image::Relocatable => {
                return Ok(self.linker_section(id)?.unwrap_or(Symbol::ABSOLUTE));
            }
            _ => return Ok(Symbol::ABSOLUTE),
        };
        let p = self.part(part)?;
        if p.output == NONE {
            return Ok(Symbol::ABSOLUTE);
        }
        let s = self.section(p.output)?;
        Ok(s.index)
    }

    pub fn global_symbol(&mut self, id: u32, name: u32) -> Result<Symbol, Stop> {
        let g = self.global(id)?;
        let section = self.global_section(id)?;
        let binding = if self.compartment_local(id)? {
            cap_common_elf::binding::Binding::Local
        } else if g.def == UNDEFINED {
            if g.refs & crate::symbols::STRONG_REF != 0 {
                cap_common_elf::binding::Binding::Global
            } else {
                cap_common_elf::binding::Binding::Weak
            }
        } else if g.binding == 2 {
            cap_common_elf::binding::Binding::Weak
        } else {
            cap_common_elf::binding::Binding::Global
        };
        let mut kind = g.kind;
        if kind == IFUNC && self.options.image == Image::Relocatable {
            kind = IFUNC;
        }
        let mut s = Symbol::new(name, binding, kind, section, 0);
        if g.def == crate::symbols::COMMON && self.options.image == Image::Relocatable {
            s.value = g.align;
        } else if g.def != UNDEFINED {
            s.value = g.address;
        }
        if g.def == crate::symbols::LINKER || g.def == crate::symbols::ABSOLUTE {
            s.kind = if g.kind == 0 { 0 } else { g.kind };
        }
        s.size = g.size;
        if g.def == crate::symbols::IN_SECTION && g.object != NONE {
            let o = self.object(g.object)?;
            if g.section < o.section_count {
                s.size = self.relaxed_size(o.parts as u32 + g.section, g.value, g.size)?;
            }
        }
        if self.bits == 32 {
            s.value &= 0xffff_ffff;
            s.size &= 0xffff_ffff;
        }
        s.visibility = g.visibility;
        Ok(s)
    }

    pub fn got_bytes(&mut self, slots: &mut Slots, relocator: &mut Relocator) -> Result<(), Stop> {
        let image = self.options.image;
        let shared = image == Image::Shared;
        let word = self.bits as u64 / 8;
        relocator.bytes.clear();
        let s = self.section(self.layout.got)?;
        let zeros = [0u8; 64];
        let mut left = s.size;
        while left > 0 {
            let n = if left < 64 { left as usize } else { 64 };
            if relocator.bytes.add(&mut self.system, &zeros[..n]).is_err() {
                return Err(self.window());
            }
            left -= n as u64;
        }
        if self.layout.dynamic != NONE {
            let d = self.section(self.layout.dynamic)?.address;
            self.put_word(relocator, 0, d)?;
        }
        let tls = self.layout.tls_start;
        let mut i = 0;
        while i < slots.table.length() {
            let slot = slots.get(self, i as u32)?;
            i += 1;
            if slot.kind == PROCEDURE {
                continue;
            }
            let (target, o) = self.slot_target(&slot)?;
            let imported = self.imported(&target)?;
            let sv = self.slot_symbol(&target, &o)?;
            let at = slot.at as u64 * word;
            match slot.kind {
                ADDRESS => {
                    if !imported {
                        self.put_word(relocator, at, sv)?;
                    }
                }
                INITIAL_EXEC => {
                    if !imported {
                        self.put_word(relocator, at, sv.wrapping_sub(tls))?;
                    }
                }
                GENERAL => {
                    if !shared {
                        self.put_word(relocator, at, 1)?;
                    }
                    if !imported {
                        self.put_word(
                            relocator,
                            at + word,
                            sv.wrapping_sub(tls).wrapping_sub(DTV),
                        )?;
                    }
                }
                _ => {
                    if !shared {
                        let r = self.part_address(self.layout.resolver)?;
                        self.put_word(relocator, at, r)?;
                        self.put_word(relocator, at + word, sv.wrapping_sub(tls))?;
                    }
                }
            }
        }
        Ok(())
    }

    pub fn got_plt_word(&mut self, slot: &Slot) -> Result<u64, Stop> {
        let (target, o) = self.slot_target(slot)?;
        if self.ifunc(&target)? && !self.imported(&target)? {
            return self.slot_symbol(&target, &o);
        }
        Ok(0)
    }

    pub fn plt_entry(&mut self, index: u32) -> Result<[u8; 16], Stop> {
        let plt = self.section(self.layout.plt)?.address + 16 * index as u64;
        let capability = self.capabilities();
        let entry_size = if capability {
            16
        } else {
            self.bits as u64 / 8
        };
        let slot = self.section(self.layout.got_plt)?.address + (2 + index as u64) * entry_size;
        let v = slot.wrapping_sub(plt);
        let auipc = pack::with_u(pack::AUIPC_T3, pack::hi20(v));
        let load = if capability {
            LY_T3_T3
        } else if self.bits == 64 {
            pack::LD_T3_T3
        } else {
            pack::LW_T3_T3
        };
        let mut out = [0u8; 16];
        Field::put32(&mut out, 0, auipc);
        Field::put32(&mut out, 4, pack::with_i(load, v));
        Field::put32(&mut out, 8, pack::JALR_T1_T3);
        Field::put32(&mut out, 12, pack::NOP);
        Ok(out)
    }

    fn put_word(&mut self, relocator: &mut Relocator, at: u64, value: u64) -> Result<(), Stop> {
        let word = self.bits as u64 / 8;
        let mut i = 0;
        while i < word {
            let b = (value >> (8 * i)) as u8;
            if relocator.bytes.set(&mut self.system, at + i, b).is_err() {
                return Err(self.window());
            }
            i += 1;
        }
        Ok(())
    }

    pub fn slot_symbol(&mut self, target: &Target, o: &Option<Object>) -> Result<u64, Stop> {
        match o {
            Some(object) if target.global == NONE => self.local_address(object, &target.symbol),
            _ => Ok(self.global(target.global)?.address),
        }
    }

    pub fn slot_target(&mut self, slot: &Slot) -> Result<(Target, Option<Object>), Stop> {
        if slot.object == NONE {
            let blank = Symbol::new(
                0,
                cap_common_elf::binding::Binding::Local,
                0,
                Symbol::ABSOLUTE,
                0,
            );
            return Ok((
                Target {
                    global: slot.index,
                    local: 0,
                    symbol: blank,
                },
                None,
            ));
        }
        let o = self.object(slot.object)?;
        let reader = self.reader(&o)?;
        let t = self.target(&o, &reader, slot.index)?;
        Ok((t, Some(o)))
    }

    fn tls_type(&self, kind: u32) -> RelocationType {
        let n = if self.bits == 64 { kind + 1 } else { kind };
        RelocationType::from_number(n)
    }

    fn word_relocations(&mut self, dynamic: &mut Dynamic) -> Result<(), Stop> {
        let count = self.parts.length() as u32;
        let mut index = 0;
        while index < count {
            let p: Part = self.part(index)?;
            index += 1;
            if p.special()
                || !p.live()
                || p.output == NONE
                || p.object == NONE
                || p.rela == 0
                || p.flags & cap_common_elf::flags::Flags::ALLOC == 0
            {
                continue;
            }
            let o = self.object(p.object)?;
            let reader = self.reader(&o)?;
            let table = self.elf_section(&o, &reader, p.rela)?;
            let mut batch = [Relocation::new(0, 0, RelocationType::None, 0); 32];
            let mut first = 0u64;
            loop {
                let n = self.elf_relocations(&o, &reader, &table, first, &mut batch)?;
                if n == 0 {
                    break;
                }
                let mut k = 0;
                while k < n {
                    let r = batch[k];
                    k += 1;
                    let number = r.kind.number();
                    let cap = number == Number::CHERI_CAPABILITY_Y
                        || number == Number::CAP_CAPABILITY_READ_ONLY
                        || number == Number::CHERI_CAPABILITY
                        || number == Number::CHERI_CAPABILITY_CODE;
                    if cap {
                        let target = self.target(&o, &reader, r.symbol)?;
                        if self.imported(&target)? {
                            let place = self.relaxed_place(index - 1, r.offset)?;
                            let sym = self.dynsym_of(&target)?;
                            let rel = Relocation::new(place, sym, r.kind, r.addend);
                            dynamic.add(self, false, rel)?;
                        }
                        continue;
                    }
                    let word = (number == Number::WORD64 && self.bits == 64)
                        || (number == Number::WORD32 && self.bits == 32);
                    match self.rows.get(number) {
                        Some(row) if row.family == Family::Absolute && word => {}
                        _ => continue,
                    }
                    let target = self.target(&o, &reader, r.symbol)?;
                    if self.absolute(&target)? {
                        continue;
                    }
                    let imported = self.imported(&target)?;
                    if !self.options.image.dynamic() && !imported {
                        continue;
                    }
                    let place = self.relaxed_place(index - 1, r.offset)?;
                    if imported {
                        let sym = self.dynsym_of(&target)?;
                        let rel = Relocation::new(place, sym, self.word_type(), r.addend);
                        dynamic.add(self, false, rel)?;
                    } else {
                        let s = if target.global == NONE {
                            self.local_address_plus(&o, &target.symbol, r.addend as u64)?
                        } else {
                            self.global(target.global)?.address
                        };
                        let rel = Relocation::new(
                            place,
                            0,
                            RelocationType::Relative,
                            s.wrapping_add(r.addend as u64) as i64,
                        );
                        dynamic.add(self, false, rel)?;
                    }
                }
                first += n as u64;
            }
        }
        Ok(())
    }

    fn word_type(&self) -> RelocationType {
        if self.bits == 64 {
            RelocationType::Word64
        } else {
            RelocationType::Word32
        }
    }
}

pub fn resolver(bits: u32) -> [u8; 8] {
    let load = if bits == 64 {
        pack::LD_A0_8_A0
    } else {
        pack::LW_A0_4_A0
    };
    let mut out = [0u8; 8];
    Field::put32(&mut out, 0, load);
    Field::put32(&mut out, 4, pack::JR_T0);
    out
}
