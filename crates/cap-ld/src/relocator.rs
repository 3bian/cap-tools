// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::bytes::Bytes;
use cap_common::text::number::hex;
use cap_common::text::words::append;
use cap_common::window::store::Store;
use cap_common_elf::field::Field;
use cap_common_elf::leb;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::relocation_type::{Number, RelocationType};
use cap_common_riscv::encoding::pack;
use cap_common_riscv::encoding::registers::{GP as GP_REGISTER, TP as TP_REGISTER};

use crate::image::Image;
use crate::linker::{Linker, NAME, NONE, Stop};
use crate::object::Object;
use crate::part::Part;
use crate::relax::{
    CALL_C, CALL_JAL, LOW_GP, LOW_TP, LOW_ZERO, PCREL_GP, TLS_DESC, TLS_GD, TLS_GD_CALL,
};
use crate::slots::{ADDRESS, DESCRIPTOR, GENERAL, INITIAL_EXEC, PROCEDURE, Slots, Target};
use crate::symbols::{IN_SECTION, UNDEFINED};
use crate::table::{Check, Encoding, Family, Op, Row};

pub const DTV: u64 = 0x800;

const LE: u64 = 1;
const GP: u64 = 2;

pub struct Relocator {
    pub bytes: Bytes,
    highs: Store,
    pub base: u64,
    pub part: u32,
    section: u64,
    relaxed: bool,
    gp: u64,
}

fn high(number: u32) -> bool {
    number == Number::GOT_HI20
        || number == Number::TLS_GOT_HI20
        || number == Number::TLS_GD_HI20
        || number == Number::PCREL_HI20
        || number == Number::TLSDESC_HI20
        || number == Number::CHERIOT_COMPARTMENT_CODE_HI
        || number == Number::CHERIOT_COMPARTMENT_DATA_HI
}

impl Relocator {
    pub fn new(linker: &mut Linker) -> Result<Relocator, Stop> {
        let dir = linker.dir();
        let d = &dir[..linker.directory_length];
        let bytes = match Bytes::new(&mut linker.system, d, linker.pages) {
            Ok(b) => b,
            Err(_) => return Err(linker.window()),
        };
        let highs = match Store::new(&mut linker.system, d, 24, linker.pages) {
            Ok(s) => s,
            Err(_) => return Err(linker.window()),
        };
        Ok(Relocator {
            bytes,
            highs,
            base: 0,
            part: NONE,
            section: 0,
            relaxed: false,
            gp: 0,
        })
    }

    pub fn finish(&mut self, linker: &mut Linker) {
        self.bytes.finish(&mut linker.system);
        self.highs.finish(&mut linker.system);
    }

    pub(crate) fn get(&mut self, linker: &mut Linker, at: u64, width: usize) -> Result<u64, Stop> {
        let mut v = 0u64;
        let mut i = 0;
        while i < width {
            match self.bytes.get(&mut linker.system, at + i as u64) {
                Ok(b) => v |= (b as u64) << (8 * i),
                Err(_) => return Err(linker.window()),
            }
            i += 1;
        }
        Ok(v)
    }

    pub(crate) fn put(
        &mut self,
        linker: &mut Linker,
        at: u64,
        width: usize,
        value: u64,
    ) -> Result<(), Stop> {
        let mut i = 0;
        while i < width {
            let b = (value >> (8 * i)) as u8;
            if self
                .bytes
                .set(&mut linker.system, at + i as u64, b)
                .is_err()
            {
                return Err(linker.window());
            }
            i += 1;
        }
        Ok(())
    }

    pub fn load(&mut self, linker: &mut Linker, o: &Object, p: &Part) -> Result<(), Stop> {
        self.bytes.clear();
        let reader = linker.reader(o)?;
        let mut chunk = [0u8; 4096];
        let mut done = 0u64;
        while done < p.size {
            let n = if p.size - done < 4096 {
                (p.size - done) as usize
            } else {
                4096
            };
            linker.elf_bytes(o, &reader, p.offset + done, &mut chunk[..n])?;
            if self.bytes.add(&mut linker.system, &chunk[..n]).is_err() {
                return Err(linker.window());
            }
            done += n as u64;
        }
        Ok(())
    }

    pub fn run(
        &mut self,
        linker: &mut Linker,
        slots: &mut Slots,
        o: &Object,
        p: &Part,
        base: u64,
    ) -> Result<(), Stop> {
        self.base = base;
        self.highs.truncate(0);
        self.relaxed = false;
        if p.rela == 0 || linker.options.image == Image::Relocatable {
            return Ok(());
        }
        self.relaxed = self.part != NONE && linker.part_records(self.part)?.1 > 0;
        self.section = (self.part as u64).wrapping_sub(o.parts);
        self.gp = if self.relaxed {
            linker.gp_address()?
        } else {
            0
        };
        let reader = linker.reader(o)?;
        let table = linker.elf_section(o, &reader, p.rela)?;
        let count = table.size / Relocation::size(o.bits) as u64;
        let mut batch = [Relocation::new(0, 0, RelocationType::None, 0); 32];
        let mut first = 0u64;
        while first < count {
            let n = linker.elf_relocations(o, &reader, &table, first, &mut batch)?;
            let mut k = 0;
            while k < n {
                let r = batch[k];
                k += 1;
                if !high(r.kind.number()) {
                    continue;
                }
                let row = match linker.rows.get(r.kind.number()) {
                    Some(row) => row,
                    None => continue,
                };
                let target = linker.target(o, &reader, r.symbol)?;
                let (v, flags) = self.high_value(linker, slots, o, &row, &r, &target)?;
                let mut b = [0u8; 24];
                Field::set(&mut b, 0, 8, r.offset);
                Field::set(&mut b, 8, 8, v);
                Field::set(&mut b, 16, 8, flags);
                if self.highs.add(&mut linker.system, &b).is_err() {
                    return Err(linker.window());
                }
            }
            first += n as u64;
        }
        let mut failed = false;
        first = 0;
        let mut pending: Option<(u64, u64)> = None;
        while first < count {
            let n = linker.elf_relocations(o, &reader, &table, first, &mut batch)?;
            let mut k = 0;
            while k < n {
                let r = batch[k];
                k += 1;
                let number = r.kind.number();
                let row = match linker.rows.get(number) {
                    Some(row) => row,
                    None => {
                        failed = true;
                        continue;
                    }
                };
                if row.family == Family::Dynamic {
                    failed = true;
                    continue;
                }
                let result = if row.family == Family::Uleb {
                    self.uleb(linker, slots, o, &reader, &row, &r, &mut pending)
                } else {
                    self.apply(linker, slots, o, &reader, &row, &r)
                };
                if result.is_err() {
                    failed = true;
                }
            }
            first += n as u64;
        }
        if let Some((offset, value)) = pending
            && self
                .write_uleb(linker, o, offset, value, Number::SET_ULEB128)
                .is_err()
        {
            failed = true;
        }
        if failed { Err(Stop) } else { Ok(()) }
    }

    fn apply(
        &mut self,
        linker: &mut Linker,
        slots: &mut Slots,
        o: &Object,
        reader: &cap_common_elf::reader::Reader,
        row: &Row,
        r: &Relocation,
    ) -> Result<(), Stop> {
        if row.family == Family::Marker {
            if row.number == Number::TLSDESC_CALL && self.relaxed {
                return self.tlsdesc_call(linker, o, reader, r);
            }
            return Ok(());
        }
        if r.offset + width(row.encoding) > self.bytes.length() {
            return Err(self.bad(linker, o, r, b": outside its section"));
        }
        if self.relaxed && linker.deleted(self.part, r.offset)? {
            return Ok(());
        }
        if row.family == Family::Align {
            return self.align(linker, o, r);
        }
        let target = linker.target(o, reader, r.symbol)?;
        if self.relaxed && self.rewrite(linker, slots, o, row, r, &target)? {
            return Ok(());
        }
        let (value, flags) = if row.label {
            self.label(linker, o, r, &target)?
        } else {
            (self.value(linker, slots, o, row, r, &target)?, 0)
        };
        if crate::cheriot::takes(linker, row) {
            return crate::cheriot::apply(self, linker, slots, o, row, r, &target, value, flags);
        }
        self.check(linker, o, row, r, value)?;
        self.encode(linker, row, r.offset, value)
    }

    fn label(
        &mut self,
        linker: &mut Linker,
        o: &Object,
        r: &Relocation,
        target: &Target,
    ) -> Result<(u64, u64), Stop> {
        let offset = self.label_offset(linker, o, target)?;
        match self.find_high(linker, offset)? {
            Some(h) => Ok(h),
            None => Err(self.bad(linker, o, r, b": no high relocation at the label it names")),
        }
    }

    fn label_offset(
        &mut self,
        linker: &mut Linker,
        o: &Object,
        target: &Target,
    ) -> Result<u64, Stop> {
        if self.relaxed {
            if target.global == NONE {
                if target.symbol.section as u64 == self.section {
                    return Ok(target.symbol.value);
                }
            } else {
                let g = linker.global(target.global)?;
                let object = linker.objects_index(o)?;
                if g.def == IN_SECTION && g.object == object && g.section as u64 == self.section {
                    return Ok(g.value);
                }
            }
        }
        let address = if target.global == NONE {
            linker.local_address(o, &target.symbol)?
        } else {
            linker.global(target.global)?.address
        };
        Ok(address.wrapping_sub(self.base))
    }

    pub(crate) fn find_high(
        &mut self,
        linker: &mut Linker,
        offset: u64,
    ) -> Result<Option<(u64, u64)>, Stop> {
        let mut i = 0;
        while i < self.highs.length() {
            let mut b = [0u8; 24];
            if self.highs.get(&mut linker.system, i, &mut b).is_err() {
                return Err(linker.window());
            }
            if Field::get(&b, 0, 8) == offset {
                return Ok(Some((Field::get(&b, 8, 8), Field::get(&b, 16, 8))));
            }
            i += 1;
        }
        Ok(None)
    }

    pub(crate) fn place(&mut self, linker: &mut Linker, offset: u64) -> Result<u64, Stop> {
        let shift = if self.relaxed {
            linker.shift(self.part, offset)?
        } else {
            0
        };
        Ok(self.base.wrapping_add(offset).wrapping_sub(shift))
    }

    fn high_value(
        &mut self,
        linker: &mut Linker,
        slots: &mut Slots,
        o: &Object,
        row: &Row,
        r: &Relocation,
        target: &Target,
    ) -> Result<(u64, u64), Stop> {
        if row.family == Family::Compartment {
            return crate::cheriot::high_value(self, linker, slots, o, r, target);
        }
        if self.relaxed {
            let number = row.number;
            let le = (number == Number::TLS_GD_HI20
                && linker
                    .find_relaxation(self.part, r.offset, TLS_GD)?
                    .is_some())
                || (number == Number::TLSDESC_HI20
                    && linker
                        .find_relaxation(self.part, r.offset, TLS_DESC)?
                        .is_some());
            if le {
                return Ok((self.tp_offset(linker, slots, o, number, r, target)?, LE));
            }
            if number == Number::PCREL_HI20
                && linker
                    .find_relaxation(self.part, r.offset, PCREL_GP)?
                    .is_some()
            {
                let a = r.addend as u64;
                let s = self.symbol(linker, slots, o, number, target, a)?;
                return Ok((s.wrapping_add(a).wrapping_sub(self.gp), GP));
            }
        }
        Ok((self.value(linker, slots, o, row, r, target)?, 0))
    }

    fn tp_offset(
        &mut self,
        linker: &mut Linker,
        slots: &mut Slots,
        o: &Object,
        number: u32,
        r: &Relocation,
        target: &Target,
    ) -> Result<u64, Stop> {
        let a = r.addend as u64;
        let s = self.symbol(linker, slots, o, number, target, a)?;
        Ok(s.wrapping_add(a).wrapping_sub(linker.layout.tls_start))
    }

    fn rewrite(
        &mut self,
        linker: &mut Linker,
        slots: &mut Slots,
        o: &Object,
        row: &Row,
        r: &Relocation,
        target: &Target,
    ) -> Result<bool, Stop> {
        let number = row.number;
        let x = r.offset;
        let part = self.part;
        match number {
            Number::CALL | Number::CALL_PLT => {
                if linker.find_relaxation(part, x, TLS_GD_CALL)?.is_some() {
                    self.put(linker, x, 4, pack::ADD_A0_A0_TP as u64)?;
                    if !linker.deleted(part, x + 4)? {
                        self.put(linker, x + 4, 4, pack::NOP as u64)?;
                    }
                    return Ok(true);
                }
                let short = linker.find_relaxation(part, x + 2, CALL_C)?.is_some();
                if !short && linker.find_relaxation(part, x + 4, CALL_JAL)?.is_none() {
                    return Ok(false);
                }
                if x + 8 > self.bytes.length() {
                    return Err(self.bad(linker, o, r, b": outside its section"));
                }
                let v = self.value(linker, slots, o, row, r, target)?;
                let rd = (self.get(linker, x + 4, 4)? >> 7) & 31;
                if short {
                    if !pack::fits_signed(v as i64, 12) || v & 1 != 0 {
                        return Err(self.bad(linker, o, r, b": the relaxed c.j is out of reach"));
                    }
                    let op = if rd == 0 { pack::C_J } else { pack::C_JAL };
                    self.put(linker, x, 2, pack::with_cj(op, v) as u64)?;
                } else {
                    if !pack::fits_signed(v as i64, 21) || v & 1 != 0 {
                        return Err(self.bad(linker, o, r, b": the relaxed jal is out of reach"));
                    }
                    let jal = pack::JAL | ((rd as u32) << 7);
                    self.put(linker, x, 4, pack::with_j(jal, v) as u64)?;
                }
                Ok(true)
            }
            Number::TLS_GD_HI20 => {
                if linker.find_relaxation(part, x, TLS_GD)?.is_none() {
                    return Ok(false);
                }
                let v = self.tp_offset(linker, slots, o, number, r, target)?;
                self.check_hi20(linker, o, r, v)?;
                let insn = self.get(linker, x, 4)?;
                let lui = (insn as u32 & pack::MASK_RD) | pack::LUI;
                self.put(linker, x, 4, pack::with_u(lui, pack::hi20(v)) as u64)?;
                Ok(true)
            }
            Number::TLSDESC_HI20 => {
                if linker.find_relaxation(part, x, TLS_DESC)?.is_none() {
                    return Ok(false);
                }
                self.put(linker, x, 4, pack::NOP as u64)?;
                Ok(true)
            }
            Number::PCREL_LO12_I | Number::PCREL_LO12_S | Number::TLSDESC_LOAD_LO12 => {
                let (v, flags) = self.label(linker, o, r, target)?;
                if number == Number::TLSDESC_LOAD_LO12 && flags & LE != 0 {
                    self.check_hi20(linker, o, r, v)?;
                    let insn = self.get(linker, x, 4)?;
                    let rs1 = ((insn >> 15) & 31) as u32;
                    let lui = pack::LUI | (rs1 << 7);
                    self.put(linker, x, 4, pack::with_u(lui, pack::hi20(v)) as u64)?;
                    return Ok(true);
                }
                if number != Number::TLSDESC_LOAD_LO12 && flags & GP != 0 {
                    self.low(linker, o, row, r, v, GP_REGISTER as u64)?;
                    return Ok(true);
                }
                Ok(false)
            }
            Number::LO12_I | Number::LO12_S => {
                let register = if linker.find_relaxation(part, x, LOW_ZERO)?.is_some() {
                    0
                } else if linker.find_relaxation(part, x, LOW_GP)?.is_some() {
                    GP_REGISTER as u64
                } else {
                    return Ok(false);
                };
                let a = r.addend as u64;
                let s = self.symbol(linker, slots, o, number, target, a)?;
                let mut v = s.wrapping_add(a);
                if register == GP_REGISTER as u64 {
                    v = v.wrapping_sub(self.gp);
                }
                self.low(linker, o, row, r, v, register)?;
                Ok(true)
            }
            Number::TPREL_LO12_I | Number::TPREL_LO12_S => {
                if linker.find_relaxation(part, x, LOW_TP)?.is_none() {
                    return Ok(false);
                }
                let v = self.tp_offset(linker, slots, o, number, r, target)?;
                self.low(linker, o, row, r, v, TP_REGISTER as u64)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn check_hi20(
        &mut self,
        linker: &mut Linker,
        o: &Object,
        r: &Relocation,
        v: u64,
    ) -> Result<(), Stop> {
        if linker.bits == 64 && !pack::fits_signed((v as i64).wrapping_add(0x800), 32) {
            return Err(self.bad(linker, o, r, b": the thread-pointer offset does not fit"));
        }
        Ok(())
    }

    fn low(
        &mut self,
        linker: &mut Linker,
        o: &Object,
        row: &Row,
        r: &Relocation,
        value: u64,
        register: u64,
    ) -> Result<(), Stop> {
        let v = if linker.bits == 32 {
            value as u32 as i32 as i64
        } else {
            value as i64
        };
        if !pack::fits_signed(v, 12) {
            return Err(self.bad(linker, o, r, b": the relaxed low part does not fit 12 bits"));
        }
        self.encode(linker, row, r.offset, value)?;
        let insn = self.get(linker, r.offset, 4)?;
        let rs1 = (insn as u32 & !pack::MASK_RS1) | ((register as u32) << 15);
        self.put(linker, r.offset, 4, rs1 as u64)
    }

    fn tlsdesc_call(
        &mut self,
        linker: &mut Linker,
        o: &Object,
        reader: &cap_common_elf::reader::Reader,
        r: &Relocation,
    ) -> Result<(), Stop> {
        if r.offset + 4 > self.bytes.length() || linker.deleted(self.part, r.offset)? {
            return Ok(());
        }
        let target = linker.target(o, reader, r.symbol)?;
        let offset = self.label_offset(linker, o, &target)?;
        if let Some((_, flags)) = self.find_high(linker, offset)?
            && flags & LE != 0
        {
            self.put(linker, r.offset, 4, pack::NOP as u64)?;
        }
        Ok(())
    }

    pub fn symbol(
        &mut self,
        linker: &mut Linker,
        slots: &mut Slots,
        o: &Object,
        number: u32,
        target: &Target,
        addend: u64,
    ) -> Result<u64, Stop> {
        if target.global == NONE {
            return linker.local_address_plus(o, &target.symbol, addend);
        }
        let g = linker.global(target.global)?;
        let call = number == Number::CALL || number == Number::CALL_PLT || number == Number::PLT32;
        if call && g.flags & crate::symbols::PLT != 0 && linker.layout.plt != NONE {
            let object = linker.objects_index(o)?;
            if let Some(slot) = slots.find(linker, PROCEDURE, object, target)? {
                let plt = linker.section(linker.layout.plt)?;
                return Ok(plt.address + 16 * slot.at as u64);
            }
        }
        if g.def == UNDEFINED && call {
            return Ok(NONE as u64);
        }
        Ok(g.address)
    }

    pub fn slot_address(
        &mut self,
        linker: &mut Linker,
        slots: &mut Slots,
        o: &Object,
        kind: u8,
        target: &Target,
    ) -> Result<u64, Stop> {
        let object = linker.objects_index(o)?;
        let slot = match slots.find(linker, kind, object, target)? {
            Some(s) => s,
            None => return Err(linker.window()),
        };
        let got = linker.section(linker.layout.got)?;
        Ok(got.address + slot.at as u64 * (linker.bits as u64 / 8))
    }

    fn value(
        &mut self,
        linker: &mut Linker,
        slots: &mut Slots,
        o: &Object,
        row: &Row,
        r: &Relocation,
        target: &Target,
    ) -> Result<u64, Stop> {
        let a = r.addend as u64;
        let p = self.place(linker, r.offset)?;
        let number = row.number;
        Ok(match row.family {
            Family::Got => {
                let kind = match number {
                    Number::TLS_GOT_HI20 => INITIAL_EXEC,
                    Number::TLS_GD_HI20 => GENERAL,
                    Number::TLSDESC_HI20 => DESCRIPTOR,
                    _ => ADDRESS,
                };
                self.slot_address(linker, slots, o, kind, target)?
                    .wrapping_add(a)
                    .wrapping_sub(p)
            }
            Family::ThreadPointer => {
                let s = self.symbol(linker, slots, o, number, target, a)?;
                let offset = s.wrapping_add(a).wrapping_sub(linker.layout.tls_start);
                if number == Number::TLS_DTPREL32 || number == Number::TLS_DTPREL64 {
                    offset.wrapping_sub(DTV)
                } else {
                    offset
                }
            }
            Family::Branch | Family::Jump | Family::Call | Family::PcRelative => {
                let s = self.symbol(linker, slots, o, number, target, a)?;
                if s == NONE as u64 {
                    0
                } else {
                    s.wrapping_add(a).wrapping_sub(p)
                }
            }
            _ => {
                let s = self.symbol(linker, slots, o, number, target, a)?;
                s.wrapping_add(a)
            }
        })
    }

    fn check(
        &mut self,
        linker: &mut Linker,
        o: &Object,
        row: &Row,
        r: &Relocation,
        value: u64,
    ) -> Result<(), Stop> {
        let v = value as i64;
        let ok = match row.check {
            Check::None | Check::Fit => true,
            Check::Aligned => {
                let p = self.place(linker, r.offset)?;
                if !p.is_multiple_of(2 * linker.bits as u64 / 8) {
                    return Err(self.bad(linker, o, r, b": the place is not capability-aligned"));
                }
                true
            }
            Check::Signed => pack::fits_signed(v, row.bits),
            Check::Either => {
                pack::fits_signed(v, row.bits) || row.bits >= 64 || value < (1u64 << row.bits)
            }
            Check::Hi20 => linker.bits == 32 || pack::fits_signed(v.wrapping_add(0x800), 32),
        };
        if !ok {
            let mut x = [0u8; 18];
            let n = hex(value, b"0x", &mut x);
            let mut why = [0u8; 64];
            let w = append(&mut why, 0, b": ");
            let w = append(&mut why, w, &x[..n]);
            let w = append(&mut why, w, b" does not fit");
            return Err(self.bad(linker, o, r, &why[..w]));
        }
        if row.even && value & 1 != 0 {
            return Err(self.bad(linker, o, r, b": the target is not 2-byte aligned"));
        }
        Ok(())
    }

    fn encode(&mut self, linker: &mut Linker, row: &Row, at: u64, value: u64) -> Result<(), Stop> {
        let v = value;
        match row.encoding {
            Encoding::None | Encoding::Uleb => Ok(()),
            Encoding::Capability => {
                let w = linker.bits as usize / 8;
                self.put(linker, at, w, v)?;
                self.put(linker, at + w as u64, w, 0)
            }
            Encoding::Word8 | Encoding::Word16 | Encoding::Word32 | Encoding::Word64 => {
                let w = width(row.encoding) as usize;
                let old = self.get(linker, at, w)?;
                let new = match row.op {
                    Op::Set => v,
                    Op::Add => old.wrapping_add(v),
                    Op::Sub => old.wrapping_sub(v),
                };
                self.put(linker, at, w, new)
            }
            Encoding::Low6 => {
                let old = self.get(linker, at, 1)?;
                let low = match row.op {
                    Op::Sub => (old & 0x3f).wrapping_sub(v),
                    Op::Add => (old & 0x3f).wrapping_add(v),
                    Op::Set => v,
                };
                self.put(linker, at, 1, (old & 0xc0) | (low & 0x3f))
            }
            Encoding::B => {
                let insn = self.get(linker, at, 4)? as u32;
                self.put(linker, at, 4, pack::with_b(insn, v) as u64)
            }
            Encoding::J => {
                let insn = self.get(linker, at, 4)? as u32;
                self.put(linker, at, 4, pack::with_j(insn, v) as u64)
            }
            Encoding::Cb => {
                let insn = self.get(linker, at, 2)? as u32;
                self.put(linker, at, 2, pack::with_cb(insn, v) as u64)
            }
            Encoding::Cj => {
                let insn = self.get(linker, at, 2)? as u32;
                self.put(linker, at, 2, pack::with_cj(insn, v) as u64)
            }
            Encoding::U => {
                let insn = self.get(linker, at, 4)? as u32;
                self.put(linker, at, 4, pack::with_u(insn, pack::hi20(v)) as u64)
            }
            Encoding::I => {
                let insn = self.get(linker, at, 4)? as u32;
                self.put(linker, at, 4, pack::with_i(insn, v) as u64)
            }
            Encoding::S => {
                let insn = self.get(linker, at, 4)? as u32;
                self.put(linker, at, 4, pack::with_s(insn, v) as u64)
            }
            Encoding::Pair => {
                let auipc = self.get(linker, at, 4)? as u32;
                self.put(linker, at, 4, pack::with_u(auipc, pack::hi20(v)) as u64)?;
                let jalr = self.get(linker, at + 4, 4)? as u32;
                self.put(linker, at + 4, 4, pack::with_i(jalr, v) as u64)
            }
        }
    }

    fn align(&mut self, linker: &mut Linker, o: &Object, r: &Relocation) -> Result<(), Stop> {
        let a = r.addend as u64;
        if a == 0 {
            return Ok(());
        }
        let mut alignment = 1u64;
        while alignment < a + 2 {
            alignment <<= 1;
        }
        let mut kept = a;
        if self.relaxed
            && let Some(padding) = linker.find_padding(self.part, r.offset, r.offset + a)?
        {
            kept = a - padding.count as u64;
            let mut at = r.offset;
            while at + 4 <= r.offset + kept {
                self.put(linker, at, 4, pack::NOP as u64)?;
                at += 4;
            }
            if at + 2 <= r.offset + kept {
                self.put(linker, at, 2, pack::C_NOP as u64)?;
            }
        }
        let end = self.place(linker, r.offset)?.wrapping_add(kept);
        if end & (alignment - 1) != 0 {
            let mut x = [0u8; 18];
            let n = hex(alignment, b"0x", &mut x);
            let mut why = [0u8; 160];
            let w = append(&mut why, 0, b": the padding does not reach a boundary of ");
            let w = append(&mut why, w, &x[..n]);
            let w = if linker.relaxing() {
                append(
                    &mut why,
                    w,
                    b" (cap-ld does not relax padding above its section's alignment)",
                )
            } else {
                append(&mut why, w, b" (--no-relax: cap-ld does not relax)")
            };
            return Err(self.bad(linker, o, r, &why[..w]));
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn uleb(
        &mut self,
        linker: &mut Linker,
        slots: &mut Slots,
        o: &Object,
        reader: &cap_common_elf::reader::Reader,
        row: &Row,
        r: &Relocation,
        pending: &mut Option<(u64, u64)>,
    ) -> Result<(), Stop> {
        let target = linker.target(o, reader, r.symbol)?;
        let s = self.symbol(linker, slots, o, row.number, &target, r.addend as u64)?;
        let value = s.wrapping_add(r.addend as u64);
        if row.op == Op::Sub {
            let set = match *pending {
                Some((offset, v)) if offset == r.offset => v,
                _ => self.read_uleb(linker, o, r)?,
            };
            *pending = None;
            return self.write_uleb(
                linker,
                o,
                r.offset,
                set.wrapping_sub(value),
                Number::SUB_ULEB128,
            );
        }
        if let Some((offset, v)) = *pending {
            self.write_uleb(linker, o, offset, v, Number::SET_ULEB128)?;
        }
        *pending = Some((r.offset, value));
        Ok(())
    }

    fn read_uleb(&mut self, linker: &mut Linker, o: &Object, r: &Relocation) -> Result<u64, Stop> {
        let mut value = 0u64;
        let mut shift = 0u32;
        let mut at = r.offset;
        loop {
            if at >= self.bytes.length() || shift > 63 {
                return Err(self.bad(linker, o, r, b": no ULEB128 at the place"));
            }
            let b = self.get(linker, at, 1)? as u8;
            at += 1;
            if leb::read_unsigned(&mut value, &mut shift, b) {
                return Ok(value);
            }
        }
    }

    fn write_uleb(
        &mut self,
        linker: &mut Linker,
        o: &Object,
        offset: u64,
        value: u64,
        number: u32,
    ) -> Result<(), Stop> {
        let mut length = 0u64;
        loop {
            if offset + length >= self.bytes.length() || length > 9 {
                let r = Relocation::new(offset, 0, RelocationType::from_number(number), 0);
                return Err(self.bad(linker, o, &r, b": no ULEB128 at the place"));
            }
            let b = self.get(linker, offset + length, 1)?;
            length += 1;
            if b & 0x80 == 0 {
                break;
            }
        }
        if 7 * length < 64 && value >> (7 * length) != 0 {
            let r = Relocation::new(offset, 0, RelocationType::from_number(number), 0);
            let mut x = [0u8; 18];
            let n = hex(value, b"0x", &mut x);
            let mut why = [0u8; 64];
            let w = append(&mut why, 0, b": ");
            let w = append(&mut why, w, &x[..n]);
            let w = append(&mut why, w, b" does not fit the ULEB128 there");
            return Err(self.bad(linker, o, &r, &why[..w]));
        }
        let mut i = 0;
        while i < length {
            let mut b = (value >> (7 * i)) & 0x7f;
            if i + 1 < length {
                b |= 0x80;
            }
            self.put(linker, offset + i, 1, b)?;
            i += 1;
        }
        Ok(())
    }

    pub(crate) fn bad(
        &mut self,
        linker: &mut Linker,
        o: &Object,
        r: &Relocation,
        why: &[u8],
    ) -> Stop {
        let mut name = [0u8; NAME];
        let n = linker.object_name(o, &mut name);
        let mut kind = [0u8; 64];
        let k = crate::slots::relocation_name(r.kind.number(), &mut kind);
        let mut at = [0u8; 18];
        let place = match self.place(linker, r.offset) {
            Ok(p) => p,
            Err(_) => self.base.wrapping_add(r.offset),
        };
        let a = hex(place, b"0x", &mut at);
        linker.error(
            b"K003",
            &[&kind[..k], b" at ", &at[..a], b" in ", &name[..n], why],
        )
    }
}

fn width(e: Encoding) -> u64 {
    match e {
        Encoding::Word8 | Encoding::Low6 | Encoding::Uleb => 1,
        Encoding::Word16 | Encoding::Cb | Encoding::Cj => 2,
        Encoding::Word64 | Encoding::Pair => 8,
        Encoding::None => 0,
        _ => 4,
    }
}
