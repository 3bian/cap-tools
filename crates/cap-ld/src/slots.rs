// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::names::Names;
use cap_common::text::number::decimal;
use cap_common::text::words::append;
use cap_common::window::store::Store;
use cap_common_elf::binding::Binding;
use cap_common_elf::field::Field;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::relocation_type::{Number, RelocationType};
use cap_common_elf::symbol::Symbol;
use cap_common_riscv::encoding::pack;

use crate::image::Image;
use crate::linker::{Linker, NAME, NONE, Stop};
use crate::object::Object;
use crate::symbols::{ABSOLUTE, DYNAMIC, Global, IFUNC, PLT, UNDEFINED};
use crate::table::Family;

pub const SLOT: usize = 24;

pub const ADDRESS: u8 = 1;
pub const INITIAL_EXEC: u8 = 2;
pub const GENERAL: u8 = 3;
pub const DESCRIPTOR: u8 = 4;
pub const PROCEDURE: u8 = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    pub kind: u8,
    pub object: u32,
    pub index: u32,
    pub at: u32,
}

impl Slot {
    pub fn read(b: &[u8]) -> Slot {
        Slot {
            kind: b[0],
            object: Field::get(b, 4, 4) as u32,
            index: Field::get(b, 8, 4) as u32,
            at: Field::get(b, 12, 4) as u32,
        }
    }

    pub fn write(&self, b: &mut [u8]) {
        b[0] = self.kind;
        b[1] = 0;
        b[2] = 0;
        b[3] = 0;
        Field::set(b, 4, 4, self.object as u64);
        Field::set(b, 8, 4, self.index as u64);
        Field::set(b, 12, 4, self.at as u64);
        Field::set(b, 16, 8, 0);
    }

    pub fn words(kind: u8) -> u32 {
        if kind == GENERAL || kind == DESCRIPTOR {
            2
        } else if kind == PROCEDURE {
            0
        } else {
            1
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub global: u32,
    pub local: u32,
    pub symbol: Symbol,
}

struct TlsSite {
    part: u32,
    p: crate::part::Part,
    total: u64,
    at: u64,
    tls_get_addr: u32,
}

pub struct Slots {
    pub keys: Names,
    pub table: Store,
    pub words: u32,
    pub plt: u32,
    pub dynamic: u64,
    pub dynamic_plt: u64,
    pub resolver: bool,
    pub refused: [bool; 256],
    pub capability: bool,
    pub capabilities: u64,
    pub entries: crate::capability::Entries,
}

impl Slots {
    pub fn new(linker: &mut Linker) -> Result<Slots, Stop> {
        let dir = linker.dir();
        let d = &dir[..linker.directory_length];
        let keys = match Names::new(&mut linker.system, d, linker.pages) {
            Ok(n) => n,
            Err(_) => return Err(linker.window()),
        };
        let table = match Store::new(&mut linker.system, d, SLOT, linker.pages) {
            Ok(t) => t,
            Err(_) => return Err(linker.window()),
        };
        let entries = crate::capability::Entries::new(linker)?;
        Ok(Slots {
            capability: linker.capabilities(),
            capabilities: 0,
            entries,
            keys,
            table,
            words: 1,
            plt: 0,
            dynamic: 0,
            dynamic_plt: 0,
            resolver: false,
            refused: [false; 256],
        })
    }

    pub fn get(&mut self, linker: &mut Linker, index: u32) -> Result<Slot, Stop> {
        let mut b = [0u8; SLOT];
        if self
            .table
            .get(&mut linker.system, index as u64, &mut b)
            .is_err()
        {
            return Err(linker.window());
        }
        Ok(Slot::read(&b))
    }

    pub fn find(
        &mut self,
        linker: &mut Linker,
        kind: u8,
        object: u32,
        target: &Target,
    ) -> Result<Option<Slot>, Stop> {
        let key = key(kind, object, target);
        match self.keys.find(&mut linker.system, &key) {
            Ok(Some(n)) => Ok(Some(self.get(linker, n.index)?)),
            Ok(None) => Ok(None),
            Err(_) => Err(linker.window()),
        }
    }

    fn make(
        &mut self,
        linker: &mut Linker,
        kind: u8,
        object: u32,
        target: &Target,
    ) -> Result<bool, Stop> {
        let key = key(kind, object, target);
        let before = self.keys.length();
        let dir = linker.dir();
        if self
            .keys
            .add(&mut linker.system, &dir[..linker.directory_length], &key)
            .is_err()
        {
            return Err(linker.window());
        }
        if self.keys.length() == before {
            return Ok(false);
        }
        let at = if kind == PROCEDURE {
            self.plt += 1;
            self.plt - 1
        } else if kind == ADDRESS && self.capability {
            self.words += self.words & 1;
            self.words += 2;
            self.capabilities += 1;
            self.words - 2
        } else {
            self.words += Slot::words(kind);
            self.words - Slot::words(kind)
        };
        let slot = Slot {
            kind,
            object: if target.global == NONE { object } else { NONE },
            index: if target.global == NONE {
                target.local
            } else {
                target.global
            },
            at,
        };
        let mut b = [0u8; SLOT];
        slot.write(&mut b);
        if self.table.add(&mut linker.system, &b).is_err() {
            return Err(linker.window());
        }
        Ok(true)
    }

    pub fn finish(&mut self, linker: &mut Linker) {
        self.keys.finish(&mut linker.system);
        self.table.finish(&mut linker.system);
        self.entries.finish(linker);
    }
}

fn key(kind: u8, object: u32, target: &Target) -> [u8; 9] {
    let mut k = [0u8; 9];
    k[0] = kind;
    if target.global == NONE {
        Field::set(&mut k, 1, 4, object as u64);
        Field::set(&mut k, 5, 4, target.local as u64);
    } else {
        Field::set(&mut k, 1, 4, NONE as u64);
        Field::set(&mut k, 5, 4, target.global as u64);
    }
    k
}

impl Linker {
    pub fn target(
        &mut self,
        o: &Object,
        reader: &cap_common_elf::reader::Reader,
        symbol: u32,
    ) -> Result<Target, Stop> {
        let blank = Symbol::new(0, Binding::Local, 0, Symbol::ABSOLUTE, 0);
        if symbol == 0 || symbol >= o.symbol_count {
            return Ok(Target {
                global: NONE,
                local: 0,
                symbol: blank,
            });
        }
        let (global, _) = self.mapped(o, symbol)?;
        if global != NONE {
            return Ok(Target {
                global,
                local: symbol,
                symbol: blank,
            });
        }
        let table = self.elf_section(o, reader, o.symtab)?;
        let mut one = [blank; 1];
        self.elf_symbols(o, reader, &table, symbol as u64, &mut one)?;
        Ok(Target {
            global: NONE,
            local: symbol,
            symbol: one[0],
        })
    }

    pub fn global(&mut self, id: u32) -> Result<Global, Stop> {
        match self.symbols.get(&mut self.system, id) {
            Some(g) => Ok(g),
            None => Err(self.window()),
        }
    }

    pub fn set_global(&mut self, id: u32, g: &Global) -> Result<(), Stop> {
        if self.symbols.set(&mut self.system, id, g) {
            Ok(())
        } else {
            Err(self.window())
        }
    }

    pub fn absolute(&mut self, target: &Target) -> Result<bool, Stop> {
        if target.global == NONE {
            return Ok(target.symbol.section == Symbol::ABSOLUTE);
        }
        let g = self.global(target.global)?;
        Ok(g.def == ABSOLUTE
            || (g.def == UNDEFINED
                && self.options.image != Image::Shared
                && !(self.has_dynamic() && g.flags & crate::symbols::SHARED_DEF != 0))
            || (g.def == crate::symbols::LINKER && g.at == crate::placement::ZERO))
    }

    pub fn imported(&mut self, target: &Target) -> Result<bool, Stop> {
        if target.global == NONE || !self.has_dynamic() {
            return Ok(false);
        }
        let g = self.global(target.global)?;
        if g.def == UNDEFINED {
            if g.flags & crate::symbols::SHARED_DEF != 0 {
                return Ok(true);
            }
            if self.options.image == Image::Shared {
                if self.options.symbolic && g.refs == crate::symbols::WEAK_REF {
                    return Ok(false);
                }
                return Ok(true);
            }
            return Ok(false);
        }
        Ok(self.preemptible(&g))
    }

    pub fn preemptible(&self, g: &Global) -> bool {
        self.options.image == Image::Shared
            && !self.options.symbolic
            && g.binding != 0
            && g.visibility & 3 == 0
            && (g.def == crate::symbols::IN_SECTION || g.def == crate::symbols::COMMON)
    }

    pub fn ifunc(&mut self, target: &Target) -> Result<bool, Stop> {
        if target.global == NONE {
            return Ok(target.symbol.kind == IFUNC);
        }
        Ok(self.global(target.global)?.kind == IFUNC)
    }

    pub fn refuse(&mut self, slots: &mut Slots, o: &Object, number: u32, why: &[u8]) -> Stop {
        if number < 256 && slots.refused[number as usize] {
            self.errors += 1;
            return Stop;
        }
        if number < 256 {
            slots.refused[number as usize] = true;
        }
        let mut name = [0u8; NAME];
        let n = self.object_name(o, &mut name);
        let mut kind = [0u8; 64];
        let k = relocation_name(number, &mut kind);
        self.error(b"K005", &[&kind[..k], b" in ", &name[..n], why])
    }

    pub fn scan(&mut self, slots: &mut Slots) -> Result<(), Stop> {
        let count = self.parts.length() as u32;
        let mut index = 0;
        let mut failed = false;
        let tls = self.static_tls();
        let tls_get_addr = if tls {
            match self.symbols.find(&mut self.system, b"__tls_get_addr") {
                Some(id) => id,
                None => NONE,
            }
        } else {
            NONE
        };
        let mut recorded = false;
        while index < count {
            let p = self.part(index)?;
            index += 1;
            if p.special()
                || !p.live()
                || p.output == NONE
                || p.object == NONE
                || p.rela == 0
                || (self.options.image != Image::Relocatable
                    && p.flags & cap_common_elf::flags::Flags::ALLOC == 0)
            {
                continue;
            }
            let o = self.object(p.object)?;
            let reader = self.reader(&o)?;
            let table = self.elf_section(&o, &reader, p.rela)?;
            if self.options.image == Image::Relocatable {
                let mut q = p;
                q.relocations = (table.size / Relocation::size(o.bits) as u64) as u32;
                self.set_part(index - 1, &q)?;
                continue;
            }
            let local = tls && self.sorted_relocations(&o, &p)?;
            let total = table.size / Relocation::size(o.bits) as u64;
            let mut call: Option<u64> = None;
            let mut vendor: Option<u64> = None;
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
                    let at = first + k as u64;
                    k += 1;
                    if crate::cheriot::vendor_pair(self, &o, &reader, &r, &mut vendor).is_err() {
                        failed = true;
                        continue;
                    }
                    if local {
                        let number = r.kind.number();
                        if (number == Number::CALL || number == Number::CALL_PLT)
                            && call == Some(r.offset)
                        {
                            call = None;
                            continue;
                        }
                        let tls_one = TlsSite {
                            part: index - 1,
                            p,
                            total,
                            at,
                            tls_get_addr,
                        };
                        match self.scan_tls(&o, &reader, &table, &r, &tls_one) {
                            Ok(Some(gd_call)) => {
                                recorded = true;
                                if gd_call != NONE as u64 {
                                    call = Some(gd_call);
                                }
                                continue;
                            }
                            Ok(None) => {}
                            Err(_) => {
                                failed = true;
                                continue;
                            }
                        }
                    }
                    if self.scan_one(slots, &o, &reader, &r).is_err() {
                        failed = true;
                    }
                }
                first += n as u64;
            }
        }
        if recorded {
            self.index_relaxations()?;
        }
        if failed { Err(Stop) } else { Ok(()) }
    }

    fn scan_tls(
        &mut self,
        o: &Object,
        reader: &cap_common_elf::reader::Reader,
        table: &cap_common_elf::section::Section,
        r: &Relocation,
        site: &TlsSite,
    ) -> Result<Option<u64>, Stop> {
        let number = r.kind.number();
        if number != Number::TLS_GD_HI20 && number != Number::TLSDESC_HI20 {
            return Ok(None);
        }
        let x = r.offset;
        if x + 16 > site.p.size {
            return Ok(None);
        }
        let target = self.target(o, reader, r.symbol)?;
        if target.global != NONE {
            let g = self.global(target.global)?;
            if g.def == UNDEFINED {
                return Ok(None);
            }
        }
        let mut after = [Relocation::new(0, 0, RelocationType::None, 0); 8];
        let mut n = 0;
        if site.at + 1 < site.total {
            n = self.elf_relocations(o, reader, table, site.at + 1, &mut after)?;
        }
        if n == 0 || after[0].kind.number() != Number::RELAX || after[0].offset != x {
            return Ok(None);
        }
        let section = ((site.part as u64).wrapping_sub(o.parts)) as u32;
        let mut words = [0u8; 16];
        self.elf_bytes(o, reader, site.p.offset + x, &mut words)?;
        let i0 = Field::get32(&words, 0);
        let i1 = Field::get32(&words, 4);
        let i2 = Field::get32(&words, 8);
        let i3 = Field::get32(&words, 12);
        if i0 & pack::AUIPC_A0_MASK != pack::AUIPC_A0 {
            return Ok(None);
        }
        if number == Number::TLS_GD_HI20 {
            let call = self.labelled_at(
                o,
                reader,
                &after,
                n,
                x + 4,
                Number::PCREL_LO12_I,
                section,
                x,
            )? && self.tls_call_at(o, reader, &after, n, x + 8, site.tls_get_addr)?;
            if !call
                || i1 & pack::NO_IMMEDIATE_MASK != pack::ADDI_A0_A0
                || i2 & pack::MASK_OPCODE != pack::AUIPC
                || i3 & pack::JALR_RA_MASK != pack::JALR_RA
            {
                return Ok(None);
            }
            if target.global != NONE {
                self.undefined(target.global)?;
            }
            let part = site.part;
            self.add_relaxation(&crate::relax::Relaxation::new(
                part,
                x,
                0,
                crate::relax::TLS_GD,
            ))?;
            self.add_relaxation(&crate::relax::Relaxation::new(
                part,
                x + 8,
                0,
                crate::relax::TLS_GD_CALL,
            ))?;
            return Ok(Some(x + 8));
        }
        let shape = self.labelled_at(
            o,
            reader,
            &after,
            n,
            x + 4,
            Number::TLSDESC_LOAD_LO12,
            section,
            x,
        )? && self.labelled_at(
            o,
            reader,
            &after,
            n,
            x + 8,
            Number::TLSDESC_ADD_LO12,
            section,
            x,
        )? && self.labelled_at(
            o,
            reader,
            &after,
            n,
            x + 12,
            Number::TLSDESC_CALL,
            section,
            x,
        )?;
        if !shape
            || i1 & pack::LOAD_A0_MASK != pack::LOAD_A0
            || i2 & pack::NO_IMMEDIATE_MASK != pack::ADDI_A0_A0
            || i3 & pack::NO_IMMEDIATE_MASK != pack::JALR_T0_T0
        {
            return Ok(None);
        }
        if target.global != NONE {
            self.undefined(target.global)?;
        }
        self.add_relaxation(&crate::relax::Relaxation::new(
            site.part,
            x,
            0,
            crate::relax::TLS_DESC,
        ))?;
        Ok(Some(NONE as u64))
    }

    #[allow(clippy::too_many_arguments)]
    fn labelled_at(
        &mut self,
        o: &Object,
        reader: &cap_common_elf::reader::Reader,
        after: &[Relocation; 8],
        n: usize,
        offset: u64,
        number: u32,
        section: u32,
        label: u64,
    ) -> Result<bool, Stop> {
        let mut i = 0;
        while i < n {
            let r = after[i];
            i += 1;
            if r.offset == offset && r.kind.number() == number {
                let t = self.target(o, reader, r.symbol)?;
                return Ok(t.global == NONE
                    && t.symbol.section == section
                    && t.symbol.value == label);
            }
        }
        Ok(false)
    }

    fn tls_call_at(
        &mut self,
        o: &Object,
        reader: &cap_common_elf::reader::Reader,
        after: &[Relocation; 8],
        n: usize,
        offset: u64,
        tls_get_addr: u32,
    ) -> Result<bool, Stop> {
        if tls_get_addr == NONE {
            return Ok(false);
        }
        let mut i = 0;
        while i < n {
            let r = after[i];
            i += 1;
            let number = r.kind.number();
            if r.offset == offset && (number == Number::CALL || number == Number::CALL_PLT) {
                let t = self.target(o, reader, r.symbol)?;
                return Ok(t.global == tls_get_addr);
            }
        }
        Ok(false)
    }

    fn scan_one(
        &mut self,
        slots: &mut Slots,
        o: &Object,
        reader: &cap_common_elf::reader::Reader,
        r: &Relocation,
    ) -> Result<(), Stop> {
        let number = r.kind.number();
        let row = match self.rows.get(number) {
            Some(row) if row.family != Family::Dynamic => row,
            Some(_) => return Err(self.refuse(slots, o, number, b": a dynamic relocation")),
            None => return Err(self.refuse(slots, o, number, b"")),
        };
        if row.family == Family::Marker || row.family == Family::Align || row.label {
            return Ok(());
        }
        if row.family == Family::Capability {
            return self.capability_relocation(slots, o, number);
        }
        let target = self.target(o, reader, r.symbol)?;
        if target.global != NONE {
            self.undefined(target.global)?;
        }
        let shared = self.options.image == Image::Shared;
        let pic = self.options.image.dynamic();
        let dynamic = self.has_dynamic();
        let imported = self.imported(&target)?;
        let ifunc = self.ifunc(&target)?;
        let absolute = self.absolute(&target)?;
        if ifunc && !dynamic {
            return Err(self.refuse(
                slots,
                o,
                number,
                b": an ifunc needs --pie, -shared, or --dynamic-linker",
            ));
        }
        match number {
            Number::GOT_HI20 | Number::GOT32_PCREL => {
                self.slot(slots, ADDRESS, o, &target, imported, ifunc, absolute)?
            }
            Number::TLS_GOT_HI20 => {
                self.slot(slots, INITIAL_EXEC, o, &target, imported, ifunc, absolute)?
            }
            Number::TLS_GD_HI20 => {
                self.slot(slots, GENERAL, o, &target, imported, ifunc, absolute)?
            }
            Number::TLSDESC_HI20 => {
                self.slot(slots, DESCRIPTOR, o, &target, imported, ifunc, absolute)?
            }
            Number::CALL | Number::CALL_PLT | Number::PLT32 => {
                if imported || ifunc {
                    self.slot(slots, PROCEDURE, o, &target, imported, ifunc, absolute)?;
                }
            }
            Number::WORD32 | Number::WORD64 => {
                if (pic && !absolute) || (dynamic && imported) {
                    if ifunc || (number == Number::WORD32 && o.bits == 64) {
                        return Err(self.refuse(
                            slots,
                            o,
                            number,
                            b": not a pointer-sized word in a position-independent output",
                        ));
                    }
                    slots.dynamic += 1;
                    if imported {
                        self.export(target.global)?;
                    }
                }
            }
            Number::HI20 | Number::LO12_I | Number::LO12_S => {
                if (pic && !absolute) || (dynamic && imported) {
                    return Err(self.refuse(
                        slots,
                        o,
                        number,
                        b": an absolute address in a position-independent output",
                    ));
                }
            }
            Number::TPREL_HI20 | Number::TPREL_LO12_I | Number::TPREL_LO12_S => {
                if shared {
                    return Err(self.refuse(
                        slots,
                        o,
                        number,
                        b": local-exec TLS in a shared object",
                    ));
                }
            }
            _ => {
                let pc = row.family == Family::Branch
                    || row.family == Family::Jump
                    || row.family == Family::PcRelative;
                if (imported || ifunc) && pc {
                    return Err(self.refuse(
                        slots,
                        o,
                        number,
                        b": a PC-relative reference to a symbol not in the output",
                    ));
                }
            }
        }
        Ok(())
    }

    fn capability_relocation(
        &mut self,
        slots: &mut Slots,
        o: &Object,
        number: u32,
    ) -> Result<(), Stop> {
        let image = self.options.image;
        if image == Image::Relocatable {
            return Ok(());
        }
        if !self.capabilities() {
            return Err(self.refuse(
                slots,
                o,
                number,
                b": a capability relocation on a target without capabilities",
            ));
        }
        if !crate::cheriot::capability_number(self, number) {
            return Err(self.refuse(
                slots,
                o,
                number,
                b": not this target's capability relocation (193 on Y, 67 or 68 on CHERIoT)",
            ));
        }
        if image == Image::Raw
            || (image.dynamic()
                && self.capability_format() != Some(cap_common_riscv::capability::Format::Y))
        {
            return Err(self.refuse(
                slots,
                o,
                number,
                b": capability relocations need a static executable's start-up code (or purecap RV64Y dynamic image)",
            ));
        }
        slots.capabilities += 1;
        Ok(())
    }

    pub fn undefined(&mut self, id: u32) -> Result<(), Stop> {
        let mut g = self.global(id)?;
        if g.def != UNDEFINED || g.refs & crate::symbols::STRONG_REF == 0 {
            return Ok(());
        }
        if self.allows_undefined()
            || g.flags & crate::symbols::REPORTED != 0
            || (self.has_dynamic() && g.flags & crate::symbols::SHARED_DEF != 0)
        {
            return Ok(());
        }
        g.flags |= crate::symbols::REPORTED;
        self.set_global(id, &g)?;
        let mut name = [0u8; NAME];
        let n = self.symbols.name(&mut self.system, id, &mut name);
        let mut by = [0u8; NAME];
        let b = if g.referrer != NONE {
            let o = self.object(g.referrer)?;
            self.object_name(&o, &mut by)
        } else {
            append(&mut by, 0, b"the command line")
        };
        Err(self.error(
            b"K001",
            &[b"`", &name[..n], b"`, referred to by ", &by[..b]],
        ))
    }

    pub fn export(&mut self, id: u32) -> Result<(), Stop> {
        let mut g = self.global(id)?;
        if g.flags & DYNAMIC == 0 {
            g.flags |= DYNAMIC;
            self.set_global(id, &g)?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn slot(
        &mut self,
        slots: &mut Slots,
        kind: u8,
        o: &Object,
        target: &Target,
        imported: bool,
        ifunc: bool,
        absolute: bool,
    ) -> Result<(), Stop> {
        let object = self.objects_index(o)?;
        if !slots.make(self, kind, object, target)? {
            return Ok(());
        }
        if imported {
            self.export(target.global)?;
        }
        let image = self.options.image;
        let shared = image == Image::Shared;
        let pic = image.dynamic();
        let dynamic = self.has_dynamic();
        match kind {
            ADDRESS => {
                if (pic && !absolute && !slots.capability) || (dynamic && (imported || ifunc)) {
                    slots.dynamic += 1;
                }
            }
            INITIAL_EXEC => {
                if shared {
                    slots.dynamic += 1;
                }
            }
            GENERAL => {
                if shared {
                    slots.dynamic += if imported { 2 } else { 1 };
                }
            }
            DESCRIPTOR => {
                if shared {
                    slots.dynamic += 1;
                } else {
                    slots.resolver = true;
                    if pic {
                        slots.dynamic += 1;
                    }
                }
            }
            _ => {
                slots.dynamic_plt += 1;
                if target.global != NONE {
                    let mut g = self.global(target.global)?;
                    g.flags |= PLT;
                    self.set_global(target.global, &g)?;
                }
            }
        }
        Ok(())
    }

    pub fn objects_index(&mut self, o: &Object) -> Result<u32, Stop> {
        let p = self.part(o.parts as u32)?;
        Ok(p.object)
    }
}

pub fn relocation_name(number: u32, out: &mut [u8; 64]) -> usize {
    let n = append(out, 0, b"R_RISCV_");
    let name = RelocationType::from_number(number).name();
    if !name.is_empty() {
        return append(out, n, name);
    }
    let mut digits = [0u8; 20];
    let d = decimal(number as u64, &mut digits);
    append(out, n, &digits[..d])
}
