// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::number::align_up;
use cap_common::window::store::Store;
use cap_common_elf::field::Field;
use cap_common_elf::flags::Flags;
use cap_common_elf::header::Header;
use cap_common_elf::reader::Reader;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::relocation_type::{Number, RelocationType};
use cap_common_elf::section::Section as ElfSection;
use cap_common_elf::segment::Segment;
use cap_common_elf::symbol::Symbol;
use cap_common_riscv::encoding::pack;

use crate::image::Image;
use crate::linker::{Linker, NONE, Stop};
use crate::object::Object;
use crate::part::Part;
use crate::relocator::Relocator;
use crate::section::INPUTS;
use crate::slots::{Slots, Target};
use crate::symbols::{IN_SECTION, UNDEFINED};

pub const RECORD: usize = 24;
const PASSES: u32 = 16;

pub const CALL_JAL: u8 = 1;
pub const CALL_C: u8 = 2;
pub const LUI: u8 = 3;
pub const LOW_ZERO: u8 = 4;
pub const LOW_GP: u8 = 5;
pub const PCREL_GP: u8 = 6;
pub const TPREL: u8 = 7;
pub const LOW_TP: u8 = 8;
pub const PADDING: u8 = 9;
pub const TLS_GD: u8 = 10;
pub const TLS_GD_CALL: u8 = 11;
pub const TLS_DESC: u8 = 12;
pub const DELETE: u8 = 13;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Relaxation {
    pub start: u64,
    pub part: u32,
    pub count: u32,
    pub before: u32,
    pub kind: u8,
}

impl Relaxation {
    pub fn new(part: u32, start: u64, count: u32, kind: u8) -> Relaxation {
        Relaxation {
            start,
            part,
            count,
            before: 0,
            kind,
        }
    }

    pub fn read(b: &[u8]) -> Relaxation {
        Relaxation {
            start: Field::get(b, 0, 8),
            part: Field::get(b, 8, 4) as u32,
            count: Field::get(b, 12, 4) as u32,
            before: Field::get(b, 16, 4) as u32,
            kind: b[20],
        }
    }

    pub fn write(&self, b: &mut [u8]) {
        Field::set(b, 0, 8, self.start);
        Field::set(b, 8, 4, self.part as u64);
        Field::set(b, 12, 4, self.count as u64);
        Field::set(b, 16, 4, self.before as u64);
        b[20] = self.kind;
        b[21] = 0;
        b[22] = 0;
        b[23] = 0;
    }
}

struct Reach {
    margin: u64,
    page: u64,
    calls: bool,
    gp_id: u32,
    gp: u64,
    final_pass: bool,
}

struct Merge {
    part: u32,
    old: u64,
    old_end: u64,
    before: u64,
    end: u64,
}

fn within(v: i64, margin: i64, limit: i64) -> bool {
    if v >= 0 {
        v + margin < limit
    } else {
        v - margin >= -limit
    }
}

fn relaxable(number: u32) -> bool {
    match number {
        Number::CALL
        | Number::CALL_PLT
        | Number::PCREL_HI20
        | Number::HI20
        | Number::LO12_I
        | Number::LO12_S
        | Number::TPREL_HI20
        | Number::TPREL_LO12_I
        | Number::TPREL_LO12_S
        | Number::TPREL_ADD
        | Number::TLSDESC_HI20
        | Number::TLSDESC_CALL => true,
        _ => false,
    }
}

impl Linker {
    pub fn relaxing(&self) -> bool {
        self.options.relax && self.options.image != Image::Relocatable
    }

    pub fn static_tls(&self) -> bool {
        self.relaxing() && !self.options.image.dynamic()
    }

    pub fn relaxation(&mut self, index: u64) -> Result<Relaxation, Stop> {
        let mut b = [0u8; RECORD];
        if self
            .layout
            .relaxations
            .get(&mut self.system, index, &mut b)
            .is_err()
        {
            return Err(self.window());
        }
        Ok(Relaxation::read(&b))
    }

    pub fn part_records(&mut self, part: u32) -> Result<(u64, u64), Stop> {
        if part as u64 >= self.layout.relaxed.length() {
            return Ok((0, 0));
        }
        let mut b = [0u8; 8];
        if self
            .layout
            .relaxed
            .get(&mut self.system, part as u64, &mut b)
            .is_err()
        {
            return Err(self.window());
        }
        Ok((Field::get(&b, 0, 4), Field::get(&b, 4, 4)))
    }

    fn records_below(&mut self, first: u64, count: u64, offset: u64) -> Result<u64, Stop> {
        let mut low = 0;
        let mut high = count;
        while low < high {
            let middle = low + (high - low) / 2;
            if self.relaxation(first + middle)?.start < offset {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        Ok(low)
    }

    pub fn shift(&mut self, part: u32, offset: u64) -> Result<u64, Stop> {
        let (first, count) = self.part_records(part)?;
        if count == 0 {
            return Ok(0);
        }
        let below = self.records_below(first, count, offset)?;
        if below == 0 {
            return Ok(0);
        }
        let r = self.relaxation(first + below - 1)?;
        let into = offset - r.start;
        let cut = if into < r.count as u64 {
            into
        } else {
            r.count as u64
        };
        Ok(r.before as u64 + cut)
    }

    pub fn deleted(&mut self, part: u32, offset: u64) -> Result<bool, Stop> {
        let (_, count) = self.part_records(part)?;
        if count == 0 {
            return Ok(false);
        }
        let a = self.shift(part, offset)?;
        let b = self.shift(part, offset + 1)?;
        Ok(b > a)
    }

    pub fn find_relaxation(
        &mut self,
        part: u32,
        start: u64,
        kind: u8,
    ) -> Result<Option<Relaxation>, Stop> {
        let (first, count) = self.part_records(part)?;
        if count == 0 {
            return Ok(None);
        }
        let mut i = self.records_below(first, count, start)?;
        while i < count {
            let r = self.relaxation(first + i)?;
            if r.start != start {
                break;
            }
            if r.kind == kind {
                return Ok(Some(r));
            }
            i += 1;
        }
        Ok(None)
    }

    pub fn find_padding(
        &mut self,
        part: u32,
        from: u64,
        to: u64,
    ) -> Result<Option<Relaxation>, Stop> {
        let (first, count) = self.part_records(part)?;
        if count == 0 {
            return Ok(None);
        }
        let mut i = self.records_below(first, count, from)?;
        while i < count {
            let r = self.relaxation(first + i)?;
            if r.start > to {
                break;
            }
            if r.kind == PADDING {
                return Ok(Some(r));
            }
            i += 1;
        }
        Ok(None)
    }

    pub fn relaxed_place(&mut self, part: u32, offset: u64) -> Result<u64, Stop> {
        let base = self.part_address(part)?;
        let shift = self.shift(part, offset)?;
        Ok(base.wrapping_add(offset).wrapping_sub(shift))
    }

    pub fn relaxed_size(&mut self, part: u32, value: u64, size: u64) -> Result<u64, Stop> {
        let (_, count) = self.part_records(part)?;
        if count == 0 || size == 0 {
            return Ok(size);
        }
        let start = value.wrapping_sub(self.shift(part, value)?);
        let end = value.wrapping_add(size);
        let end = end.wrapping_sub(self.shift(part, end)?);
        Ok(end.wrapping_sub(start))
    }

    pub fn gp_symbol(&mut self) -> Result<u32, Stop> {
        match self.symbols.find(&mut self.system, b"__global_pointer$") {
            Some(id) => {
                if self.global(id)?.def == UNDEFINED {
                    Ok(NONE)
                } else {
                    Ok(id)
                }
            }
            None => Ok(NONE),
        }
    }

    pub fn gp_address(&mut self) -> Result<u64, Stop> {
        let id = self.gp_symbol()?;
        if id == NONE {
            return Ok(0);
        }
        Ok(self.global(id)?.address)
    }

    pub fn add_relaxation(&mut self, r: &Relaxation) -> Result<(), Stop> {
        let mut b = [0u8; RECORD];
        r.write(&mut b);
        if self.layout.relaxations.add(&mut self.system, &b).is_err() {
            return Err(self.window());
        }
        Ok(())
    }

    pub fn index_relaxations(&mut self) -> Result<(), Stop> {
        let parts = self.parts.length();
        self.layout.relaxed.truncate(0);
        let zero = [0u8; 8];
        let mut i = 0;
        while i < parts {
            if self.layout.relaxed.add(&mut self.system, &zero).is_err() {
                return Err(self.window());
            }
            i += 1;
        }
        let count = self.layout.relaxations.length();
        let mut k = 0;
        while k < count {
            let r = self.relaxation(k)?;
            k += 1;
            if r.part as u64 >= parts {
                continue;
            }
            let mut b = [0u8; 8];
            if self
                .layout
                .relaxed
                .get(&mut self.system, r.part as u64, &mut b)
                .is_err()
            {
                return Err(self.window());
            }
            let n = Field::get(&b, 4, 4);
            if n == 0 {
                Field::set(&mut b, 0, 4, k - 1);
            }
            Field::set(&mut b, 4, 4, n + 1);
            if self
                .layout
                .relaxed
                .set(&mut self.system, r.part as u64, &b)
                .is_err()
            {
                return Err(self.window());
            }
        }
        Ok(())
    }

    pub fn relocation_at(
        &mut self,
        o: &Object,
        reader: &Reader,
        table: &ElfSection,
        count: u64,
        index: u64,
    ) -> Result<Option<Relocation>, Stop> {
        if index >= count {
            return Ok(None);
        }
        let mut one = [Relocation::new(0, 0, RelocationType::None, 0); 1];
        let n = self.elf_relocations(o, reader, table, index, &mut one)?;
        if n == 0 { Ok(None) } else { Ok(Some(one[0])) }
    }

    pub fn relax_follows(
        &mut self,
        o: &Object,
        reader: &Reader,
        table: &ElfSection,
        count: u64,
        index: u64,
        offset: u64,
    ) -> Result<bool, Stop> {
        match self.relocation_at(o, reader, table, count, index + 1)? {
            Some(r) => Ok(r.kind.number() == Number::RELAX && r.offset == offset),
            None => Ok(false),
        }
    }

    pub fn sorted_relocations(&mut self, o: &Object, p: &Part) -> Result<bool, Stop> {
        let reader = self.reader(o)?;
        let table = self.elf_section(o, &reader, p.rela)?;
        let count = table.size / Relocation::size(o.bits) as u64;
        let mut batch = [Relocation::new(0, 0, RelocationType::None, 0); 32];
        let mut first = 0u64;
        let mut last = 0u64;
        while first < count {
            let n = self.elf_relocations(o, &reader, &table, first, &mut batch)?;
            if n == 0 {
                break;
            }
            let mut k = 0;
            while k < n {
                if batch[k].offset < last {
                    return Ok(false);
                }
                last = batch[k].offset;
                k += 1;
            }
            first += n as u64;
        }
        Ok(true)
    }

    pub fn relax(&mut self, slots: &mut Slots) -> Result<(), Stop> {
        if !self.relaxing() {
            return Ok(());
        }
        let dir = self.dir();
        let d = &dir[..self.directory_length];
        let mut next = match Store::new(&mut self.system, d, RECORD, self.pages) {
            Ok(s) => s,
            Err(_) => return Err(self.window()),
        };
        let mut relocator = match Relocator::new(self) {
            Ok(r) => r,
            Err(e) => {
                next.finish(&mut self.system);
                return Err(e);
            }
        };
        let result = self.relax_passes(slots, &mut relocator, &mut next);
        relocator.finish(self);
        next.finish(&mut self.system);
        result
    }

    fn relax_passes(
        &mut self,
        slots: &mut Slots,
        relocator: &mut Relocator,
        next: &mut Store,
    ) -> Result<(), Stop> {
        if self.layout.relaxed.length() == 0 {
            self.index_relaxations()?;
        }
        let mut pass = 0;
        let mut final_passes = 0u32;
        loop {
            let final_pass = pass >= PASSES;
            let changed = self.relax_pass(slots, relocator, next, final_pass)?;
            if changed {
                self.commit(next)?;
                self.relayout()?;
                self.addresses()?;
                self.symbol_addresses()?;
            }
            if final_pass {
                final_passes += 1;
                if !changed || final_passes >= 4 {
                    return Ok(());
                }
                continue;
            }
            pass = if changed { pass + 1 } else { PASSES };
        }
    }

    fn commit(&mut self, next: &mut Store) -> Result<(), Stop> {
        self.layout.relaxations.truncate(0);
        let mut b = [0u8; RECORD];
        let mut i = 0;
        while i < next.length() {
            if next.get(&mut self.system, i, &mut b).is_err() {
                return Err(self.window());
            }
            if self.layout.relaxations.add(&mut self.system, &b).is_err() {
                return Err(self.window());
            }
            i += 1;
        }
        self.index_relaxations()
    }

    fn relayout(&mut self) -> Result<(), Stop> {
        let count = self.sections.length() as u32;
        let mut id = 0;
        while id < count {
            let mut s = self.section(id)?;
            id += 1;
            if s.synthetic != INPUTS || s.first == NONE {
                continue;
            }
            let mut any = false;
            let mut index = s.first;
            while index != NONE {
                if self.part_records(index)?.1 > 0 {
                    any = true;
                    break;
                }
                index = self.part(index)?.next;
            }
            if !any {
                continue;
            }
            let mut size = 0u64;
            index = s.first;
            while index != NONE {
                let mut p = self.part(index)?;
                let align = if p.align == 0 { 1 } else { p.align };
                p.at = align_up(size, align);
                size = p.at + p.size - self.shift(index, p.size)?;
                self.set_part(index, &p)?;
                index = p.next;
            }
            s.size = size;
            self.set_section(id - 1, &s)?;
        }
        Ok(())
    }

    fn reach(&mut self, final_pass: bool) -> Result<Reach, Stop> {
        let count = self.layout.order.length();
        let mut margin = 1u64;
        let mut first = true;
        let mut fixed = false;
        let mut k = 0;
        while k < count {
            let id = self.get_order(k)?;
            k += 1;
            let s = self.section(id)?;
            if !s.alloc() {
                continue;
            }
            if s.align > margin {
                margin = s.align;
            }
            if s.fixed && !first {
                fixed = true;
            }
            first = false;
        }
        let mut gp_id = NONE;
        if self.options.relax_gp && !self.options.image.dynamic() && !fixed && !self.cheriot() {
            gp_id = self.gp_symbol()?;
        }
        let gp = if gp_id == NONE {
            0
        } else {
            self.global(gp_id)?.address
        };
        Ok(Reach {
            margin,
            page: self.options.page_size,
            calls: !fixed,
            gp_id,
            gp,
            final_pass,
        })
    }

    fn reaches(&self, from: u64, to: u64, limit: i64, reach: &Reach) -> bool {
        let d = to.wrapping_sub(from) as i64;
        let (low, high) = if from <= to { (from, to) } else { (to, from) };
        let mut margin = reach.margin as i64;
        let mut i = 0;
        while i < self.layout.segment_count {
            let s = self.layout.segments[i];
            i += 1;
            if s.kind == Segment::LOAD && s.address > low && s.address <= high {
                margin += reach.page as i64;
                break;
            }
        }
        within(d, margin, limit)
    }

    fn relax_pass(
        &mut self,
        slots: &mut Slots,
        relocator: &mut Relocator,
        next: &mut Store,
        final_pass: bool,
    ) -> Result<bool, Stop> {
        next.truncate(0);
        let reach = self.reach(final_pass)?;
        let count = self.parts.length() as u32;
        let mut changed = false;
        let mut index = 0;
        while index < count {
            let p = self.part(index)?;
            let (first, n) = self.part_records(index)?;
            let mut merge = Merge {
                part: index,
                old: first,
                old_end: first + n,
                before: 0,
                end: 0,
            };
            let code = !p.special()
                && p.live()
                && p.output != NONE
                && p.object != NONE
                && p.rela != 0
                && p.flags & Flags::EXECUTE != 0;
            if code {
                let o = self.object(p.object)?;
                if self.sorted_relocations(&o, &p)?
                    && self.relax_part(slots, relocator, next, &mut merge, &o, &p, &reach)?
                {
                    changed = true;
                }
            }
            self.flush(next, &mut merge, u64::MAX, false)?;
            index += 1;
        }
        Ok(changed)
    }

    fn flush(
        &mut self,
        next: &mut Store,
        merge: &mut Merge,
        start: u64,
        equal: bool,
    ) -> Result<(), Stop> {
        while merge.old < merge.old_end {
            let r = self.relaxation(merge.old)?;
            if r.start < start || (equal && r.start == start && r.count == 0) {
                merge.old += 1;
                self.push(next, merge, r)?;
            } else {
                break;
            }
        }
        Ok(())
    }

    fn push(&mut self, next: &mut Store, merge: &mut Merge, r: Relaxation) -> Result<(), Stop> {
        let mut r = r;
        r.before = merge.before as u32;
        let mut b = [0u8; RECORD];
        r.write(&mut b);
        if next.add(&mut self.system, &b).is_err() {
            return Err(self.window());
        }
        merge.before += r.count as u64;
        let end = r.start + r.count as u64;
        if end > merge.end {
            merge.end = end;
        }
        Ok(())
    }

    fn offer(
        &mut self,
        next: &mut Store,
        merge: &mut Merge,
        start: u64,
        count: u32,
        kind: u8,
    ) -> Result<bool, Stop> {
        self.flush(next, merge, start, count > 0)?;
        if start < merge.end {
            return Ok(false);
        }
        if merge.old < merge.old_end {
            let r = self.relaxation(merge.old)?;
            if (count > 0 && start + count as u64 > r.start)
                || (count == 0 && r.count > 0 && r.start == start)
            {
                return Ok(false);
            }
        }
        let r = Relaxation::new(merge.part, start, count, kind);
        self.push(next, merge, r)?;
        Ok(true)
    }

    #[allow(clippy::too_many_arguments)]
    fn relax_part(
        &mut self,
        slots: &mut Slots,
        relocator: &mut Relocator,
        next: &mut Store,
        merge: &mut Merge,
        o: &Object,
        p: &Part,
        reach: &Reach,
    ) -> Result<bool, Stop> {
        let reader = self.reader(o)?;
        let table = self.elf_section(o, &reader, p.rela)?;
        let count = table.size / Relocation::size(o.bits) as u64;
        let base = self.part_address(merge.part)?;
        let rvc = o.flags & Header::RVC != 0;
        let mut changed = false;
        let mut batch = [Relocation::new(0, 0, RelocationType::None, 0); 32];
        let mut first = 0u64;
        let mut vendor: Option<u64> = None;
        while first < count {
            let n = self.elf_relocations(o, &reader, &table, first, &mut batch)?;
            if n == 0 {
                break;
            }
            let mut k = 0;
            while k < n {
                let r = batch[k];
                let at = first + k as u64;
                k += 1;
                let number = r.kind.number();
                let after_vendor = vendor == Some(r.offset);
                vendor = None;
                if after_vendor {
                    continue;
                }
                if number == Number::VENDOR {
                    vendor = Some(r.offset);
                    continue;
                }
                if reach.final_pass {
                    if number == Number::ALIGN && self.padding(next, merge, p, &r, rvc)? {
                        changed = true;
                    }
                    continue;
                }
                if !relaxable(number)
                    || !self.relax_follows(o, &reader, &table, count, at, r.offset)?
                {
                    continue;
                }
                if self.relax_one(
                    slots, relocator, next, merge, o, &reader, p, &r, base, rvc, reach,
                )? {
                    changed = true;
                }
            }
            first += n as u64;
        }
        Ok(changed)
    }

    #[allow(clippy::too_many_arguments)]
    fn relax_one(
        &mut self,
        slots: &mut Slots,
        relocator: &mut Relocator,
        next: &mut Store,
        merge: &mut Merge,
        o: &Object,
        reader: &Reader,
        p: &Part,
        r: &Relocation,
        base: u64,
        rvc: bool,
        reach: &Reach,
    ) -> Result<bool, Stop> {
        let number = r.kind.number();
        let part = merge.part;
        let x = r.offset;
        let a = r.addend as u64;
        match number {
            Number::CALL | Number::CALL_PLT => {
                if x + 8 > p.size {
                    return Ok(false);
                }
                if self.find_relaxation(part, x, TLS_GD_CALL)?.is_some() {
                    if self.find_relaxation(part, x + 4, DELETE)?.is_some() {
                        return Ok(false);
                    }
                    return self.offer(next, merge, x + 4, 4, DELETE);
                }
                if !reach.calls
                    || self.find_relaxation(part, x + 4, CALL_JAL)?.is_some()
                    || self.find_relaxation(part, x + 2, CALL_C)?.is_some()
                {
                    return Ok(false);
                }
                let target = self.target(o, reader, r.symbol)?;
                let s = relocator.symbol(self, slots, o, number, &target, a)?;
                if s == NONE as u64 {
                    return Ok(false);
                }
                let to = s.wrapping_add(a);
                if to & 1 != 0 {
                    return Ok(false);
                }
                let from = base.wrapping_add(x).wrapping_sub(self.shift(part, x)?);
                let mut b = [0u8; 4];
                self.elf_bytes(o, reader, p.offset + x + 4, &mut b)?;
                let jalr = Field::get32(&b, 0);
                if jalr & pack::JALR_MASK != pack::JALR {
                    return Ok(false);
                }
                let rd = (jalr >> 7) & 31;
                if rvc
                    && (rd == 0 || (rd == 1 && self.bits == 32))
                    && self.reaches(from, to, 1 << 11, reach)
                {
                    return self.offer(next, merge, x + 2, 6, CALL_C);
                }
                if self.reaches(from, to, 1 << 20, reach) {
                    return self.offer(next, merge, x + 4, 4, CALL_JAL);
                }
                Ok(false)
            }
            Number::HI20 => {
                if self.find_relaxation(part, x, LUI)?.is_some() {
                    return Ok(false);
                }
                if self.low_base(slots, relocator, o, reader, r, reach, true)? == 0 {
                    return Ok(false);
                }
                self.offer(next, merge, x, 4, LUI)
            }
            Number::LO12_I | Number::LO12_S => {
                if self.find_relaxation(part, x, LOW_ZERO)?.is_some()
                    || self.find_relaxation(part, x, LOW_GP)?.is_some()
                {
                    return Ok(false);
                }
                let kind = self.low_base(slots, relocator, o, reader, r, reach, true)?;
                if kind == 0 {
                    return Ok(false);
                }
                self.offer(next, merge, x, 0, kind)
            }
            Number::PCREL_HI20 => {
                if self.find_relaxation(part, x, PCREL_GP)?.is_some() {
                    return Ok(false);
                }
                if self.low_base(slots, relocator, o, reader, r, reach, false)? != LOW_GP {
                    return Ok(false);
                }
                self.offer(next, merge, x, 4, PCREL_GP)
            }
            Number::TPREL_HI20 | Number::TPREL_ADD => {
                if self.find_relaxation(part, x, TPREL)?.is_some()
                    || !self.tp_fits(slots, relocator, o, reader, r, reach)?
                {
                    return Ok(false);
                }
                self.offer(next, merge, x, 4, TPREL)
            }
            Number::TPREL_LO12_I | Number::TPREL_LO12_S => {
                if self.find_relaxation(part, x, LOW_TP)?.is_some()
                    || !self.tp_fits(slots, relocator, o, reader, r, reach)?
                {
                    return Ok(false);
                }
                self.offer(next, merge, x, 0, LOW_TP)
            }
            Number::TLSDESC_HI20 => {
                if self.find_relaxation(part, x, TLS_DESC)?.is_none()
                    || self.find_relaxation(part, x, DELETE)?.is_some()
                {
                    return Ok(false);
                }
                self.offer(next, merge, x, 4, DELETE)
            }
            Number::TLSDESC_CALL => {
                let target = self.target(o, reader, r.symbol)?;
                let section = (part as u64).wrapping_sub(o.parts);
                if target.global != NONE || target.symbol.section as u64 != section {
                    return Ok(false);
                }
                let label = target.symbol.value;
                if self.find_relaxation(part, label, TLS_DESC)?.is_none()
                    || self.find_relaxation(part, x, DELETE)?.is_some()
                {
                    return Ok(false);
                }
                self.offer(next, merge, x, 4, DELETE)
            }
            _ => Ok(false),
        }
    }

    fn fits12(&self, v: u64) -> bool {
        let x = if self.bits == 32 {
            v as u32 as i32 as i64
        } else {
            v as i64
        };
        pack::fits_signed(x, 12)
    }

    pub(crate) fn target_size(&mut self, target: &Target) -> Result<u64, Stop> {
        if target.global == NONE {
            return Ok(target.symbol.size);
        }
        Ok(self.global(target.global)?.size)
    }

    fn target_in_code(&mut self, o: &Object, target: &Target) -> Result<bool, Stop> {
        if target.global == NONE {
            let s = target.symbol.section;
            if s == Symbol::ABSOLUTE || s == Symbol::UNDEFINED || s >= o.section_count {
                return Ok(false);
            }
            let p = self.part(o.parts as u32 + s)?;
            return Ok(p.flags & Flags::EXECUTE != 0);
        }
        let g = self.global(target.global)?;
        if g.def != IN_SECTION || g.object == NONE {
            return Ok(false);
        }
        let owner = self.object(g.object)?;
        if g.section >= owner.section_count {
            return Ok(false);
        }
        let p = self.part(owner.parts as u32 + g.section)?;
        Ok(p.flags & Flags::EXECUTE != 0)
    }

    #[allow(clippy::too_many_arguments)]
    fn low_base(
        &mut self,
        slots: &mut Slots,
        relocator: &mut Relocator,
        o: &Object,
        reader: &Reader,
        r: &Relocation,
        reach: &Reach,
        zero: bool,
    ) -> Result<u8, Stop> {
        let number = r.kind.number();
        let target = self.target(o, reader, r.symbol)?;
        let a = r.addend as u64;
        if self.target_in_code(o, &target)? {
            return Ok(0);
        }
        let s = relocator.symbol(self, slots, o, number, &target, a)?;
        let size = self.target_size(&target)?;
        let v = s.wrapping_add(a);
        if zero {
            let absolute = self.absolute(&target)?;
            if self.fits12(v)
                && (absolute
                    || (self.fits12(s) && self.fits12(s.wrapping_add(size)) && r.addend >= -2048))
            {
                return Ok(LOW_ZERO);
            }
        }
        if reach.gp_id == NONE || target.global == reach.gp_id {
            return Ok(0);
        }
        let low = if (v as i64) < (s as i64) { v } else { s };
        let end = s.wrapping_add(size);
        let high = if (v as i64) > (end as i64) { v } else { end };
        if self.reaches(reach.gp, low, 2048, reach) && self.reaches(reach.gp, high, 2048, reach) {
            return Ok(LOW_GP);
        }
        Ok(0)
    }

    fn tp_fits(
        &mut self,
        slots: &mut Slots,
        relocator: &mut Relocator,
        o: &Object,
        reader: &Reader,
        r: &Relocation,
        reach: &Reach,
    ) -> Result<bool, Stop> {
        let number = r.kind.number();
        let target = self.target(o, reader, r.symbol)?;
        let a = r.addend as u64;
        let s = relocator.symbol(self, slots, o, number, &target, a)?;
        let size = self.target_size(&target)?;
        let t = self.layout.tls_start;
        let v = s.wrapping_add(a).wrapping_sub(t) as i64;
        let low = s.wrapping_sub(t) as i64;
        let high = s.wrapping_add(size).wrapping_sub(t) as i64;
        let m = reach.margin as i64;
        Ok(within(v, m, 2048) && within(low, m, 2048) && within(high, m, 2048))
    }

    fn padding(
        &mut self,
        next: &mut Store,
        merge: &mut Merge,
        p: &Part,
        r: &Relocation,
        rvc: bool,
    ) -> Result<bool, Stop> {
        let a = r.addend as u64;
        if a == 0 || r.offset + a > p.size {
            return Ok(false);
        }
        let mut alignment = 1u64;
        while alignment < a + 2 {
            alignment <<= 1;
        }
        let align = if p.align == 0 { 1 } else { p.align };
        if alignment > align {
            return Ok(false);
        }
        self.flush(next, merge, r.offset, false)?;
        let at = r.offset.wrapping_sub(merge.before);
        let kept = (alignment - (at & (alignment - 1))) & (alignment - 1);
        if kept >= a || kept & 1 != 0 || (kept & 2 != 0 && !rvc) {
            return Ok(false);
        }
        self.offer(next, merge, r.offset + kept, (a - kept) as u32, PADDING)
    }
}
