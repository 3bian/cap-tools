// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::number::{align_up, hex};
use cap_common::text::words::{append, copy};
use cap_common::window::store::Store;
use cap_common_elf::binding::Binding;
use cap_common_elf::field::Field;
use cap_common_elf::flags::Flags;
use cap_common_elf::header::Header;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::section_names::grouped;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::segment::Segment;
use cap_common_elf::strings::Strings;
use cap_common_elf::symbol::Symbol;

use crate::image::Image;
use crate::linker::{Linker, NAME, NONE, Stop};
use crate::options::{ALIGN, DEFINE, ORDER, SECTION_START};
use crate::part::{COMMONS, LIVE, Part, RESOLVER};
use crate::section::{
    DYNAMIC, DYNSTR, DYNSYM, EH_FRAME_HDR, GOT, GOT_PLT, HASH, INPUTS, INTERP, PLT, RELA_DYN,
    RELA_PLT, Section,
};
use crate::slots::Slots;
use crate::symbols::{ABSOLUTE, COMMON, IN_SECTION, LINKER, UNDEFINED};

pub const START: u32 = 0;
pub const END: u32 = 1;
pub const GP: u32 = 2;
pub const ALIAS: u32 = 3;
pub const ZERO: u32 = 4;
pub const DATA_END: u32 = 5;
pub const ALL_END: u32 = 6;
pub const BSS_START: u32 = 7;
pub const TLS_START: u32 = 8;
pub const DIFF: u32 = 9;

pub const PAGE: u64 = 0x1000;
pub const EXECUTABLE_BASE: u64 = 0x10000;
pub const SEGMENTS: usize = 64;

pub fn group(name: &[u8], image: Image, out: &mut [u8]) -> usize {
    let mut chosen = name;
    if image != Image::Relocatable
        && let Some(g) = grouped(name)
    {
        chosen = g;
    }
    copy(out, chosen)
}

pub struct Layout {
    pub order: Store,
    pub segments: [Segment; SEGMENTS],
    pub segment_count: usize,
    pub headers: bool,
    pub tls_start: u64,
    pub tls_end: u64,
    pub entry: u64,
    pub got: u32,
    pub plt: u32,
    pub got_plt: u32,
    pub rela_dyn: u32,
    pub rela_plt: u32,
    pub dynamic: u32,
    pub dynsym: u32,
    pub dynstr: u32,
    pub hash: u32,
    pub interp: u32,
    pub eh_frame_hdr: u32,
    pub eh_frame_fdes: u32,
    pub needed: [u32; 64],
    pub needed_names: [[u8; 128]; 64],
    pub needed_lengths: [u8; 64],
    pub needed_files: [u32; 64],
    pub needed_count: usize,
    pub resolver: u32,
    pub dynsym_count: u32,
    pub buckets: u32,
    pub dynamic_entries: u32,
    pub dynstr_table: Strings,
    pub strtab: Strings,
    pub shstrtab: Strings,
    pub symtab_count: u32,
    pub symtab_locals: u32,
    pub symtab_index: u32,
    pub strtab_index: u32,
    pub shstrtab_index: u32,
    pub section_count: u32,
    pub note_taken: bool,
    pub build_id: u32,
    pub attributes_taken: bool,
    pub relaxations: Store,
    pub relaxed: Store,
}

impl Layout {
    pub fn new(
        system: &mut cap_common::system::system::System,
        directory: &[u8],
        pages: u32,
    ) -> Option<Layout> {
        let order = match Store::new(system, directory, 4, pages) {
            Ok(s) => s,
            Err(_) => return None,
        };
        let dynstr_table = match Strings::new(system, directory, pages) {
            Ok(s) => s,
            Err(_) => return None,
        };
        let strtab = match Strings::new(system, directory, pages) {
            Ok(s) => s,
            Err(_) => return None,
        };
        let shstrtab = match Strings::new(system, directory, pages) {
            Ok(s) => s,
            Err(_) => return None,
        };
        let relaxations = match Store::new(system, directory, crate::relax::RECORD, pages) {
            Ok(s) => s,
            Err(_) => return None,
        };
        let relaxed = match Store::new(system, directory, 8, pages) {
            Ok(s) => s,
            Err(_) => return None,
        };
        Some(Layout {
            order,
            segments: [Segment::new(0, 0); SEGMENTS],
            segment_count: 0,
            headers: false,
            tls_start: 0,
            tls_end: 0,
            entry: 0,
            got: NONE,
            plt: NONE,
            got_plt: NONE,
            rela_dyn: NONE,
            rela_plt: NONE,
            dynamic: NONE,
            dynsym: NONE,
            dynstr: NONE,
            hash: NONE,
            interp: NONE,
            eh_frame_hdr: NONE,
            eh_frame_fdes: 0,
            needed: [0; 64],
            needed_names: [[0; 128]; 64],
            needed_lengths: [0; 64],
            needed_files: [NONE; 64],
            needed_count: 0,
            resolver: NONE,
            dynsym_count: 0,
            buckets: 0,
            dynamic_entries: 0,
            dynstr_table,
            strtab,
            shstrtab,
            symtab_count: 0,
            symtab_locals: 0,
            symtab_index: 0,
            strtab_index: 0,
            shstrtab_index: 0,
            section_count: 0,
            note_taken: false,
            build_id: NONE,
            attributes_taken: false,
            relaxations,
            relaxed,
        })
    }

    pub fn finish(&mut self, system: &mut cap_common::system::system::System) {
        self.order.finish(system);
        self.dynstr_table.finish(system);
        self.strtab.finish(system);
        self.shstrtab.finish(system);
        self.relaxations.finish(system);
        self.relaxed.finish(system);
    }
}

pub fn elf_hash(name: &[u8]) -> u32 {
    let mut h: u32 = 0;
    let mut i = 0;
    while i < name.len() {
        h = (h << 4).wrapping_add(name[i] as u32);
        let g = h & 0xf000_0000;
        if g != 0 {
            h ^= g >> 24;
        }
        h &= !g;
        i += 1;
    }
    h
}

fn class(s: &Section) -> u32 {
    if !s.alloc() {
        return 6;
    }
    let tls = s.flags & Flags::TLS != 0;
    if s.flags & Flags::EXECUTE != 0 {
        0
    } else if s.flags & Flags::WRITE == 0 {
        1
    } else if tls && !s.nobits() {
        2
    } else if tls {
        3
    } else if !s.nobits() {
        4
    } else {
        5
    }
}

impl Linker {
    fn command_line_order(&mut self, out: &mut Store) -> Result<(), Stop> {
        let files = self.options.inputs.length() as u32;
        let objects = self.objects.length() as u32;
        let mut file = 0;
        while file < files {
            let mut found_plain = false;
            let mut i = 0;
            while i < objects {
                let o = self.object(i)?;
                if o.member == 0 && o.file == file {
                    self.push_u32(out, i)?;
                    found_plain = true;
                    break;
                }
                i += 1;
            }
            if found_plain {
                file += 1;
                continue;
            }
            let mut last = 0u64;
            loop {
                let mut best = NONE;
                let mut best_header = u64::MAX;
                let mut j = 0;
                while j < objects {
                    let o = self.object(j)?;
                    if o.member != 0 && o.file == file && o.header > last && o.header < best_header
                    {
                        best = j;
                        best_header = o.header;
                    }
                    j += 1;
                }
                if best == NONE {
                    break;
                }
                self.push_u32(out, best)?;
                last = best_header;
            }
            file += 1;
        }
        Ok(())
    }

    pub fn push_u32(&mut self, out: &mut Store, value: u32) -> Result<(), Stop> {
        let mut b = [0u8; 4];
        Field::set(&mut b, 0, 4, value as u64);
        if out.add(&mut self.system, &b).is_err() {
            return Err(self.window());
        }
        Ok(())
    }

    pub fn get_u32(&mut self, from: &mut Store, index: u64) -> Result<u32, Stop> {
        let mut b = [0u8; 4];
        if from.get(&mut self.system, index, &mut b).is_err() {
            return Err(self.window());
        }
        Ok(Field::get(&b, 0, 4) as u32)
    }

    pub fn group_sections(&mut self) -> Result<(), Stop> {
        let dir = self.dir();
        let mut order = match Store::new(
            &mut self.system,
            &dir[..self.directory_length],
            4,
            self.pages,
        ) {
            Ok(s) => s,
            Err(_) => return Err(self.window()),
        };
        let result = self.group_in(&mut order);
        order.finish(&mut self.system);
        result?;
        if self.options.image != Image::Relocatable {
            self.place_commons()?;
        }
        Ok(())
    }

    fn group_in(&mut self, order: &mut Store) -> Result<(), Stop> {
        self.command_line_order(order)?;
        let first = self.handler_parts()?;
        let mut h = 0;
        while h < first.len() {
            if first[h] != NONE {
                let mut name = [0u8; NAME];
                let n = self.part_name(first[h], &mut name)?;
                self.group_walk(order, true, &name[..n], first[h])?;
            }
            h += 1;
        }
        if self.options.compartment {
            let mut k = 0;
            while k < order.length() {
                let index = self.get_u32(order, k)?;
                k += 1;
                let o = self.object(index)?;
                let reader = self.reader(&o)?;
                let names = self.elf_section(&o, &reader, o.names)?;
                let mut i = 1;
                while i < o.section_count {
                    let part_index = o.parts as u32 + i;
                    i += 1;
                    let p = self.part(part_index)?;
                    if p.special() || !p.live() || p.output != NONE {
                        continue;
                    }
                    let mut name = [0u8; NAME];
                    let n = self.elf_name(&o, &reader, &names, p.name, &mut name)?;
                    if &name[..n] == b".text" {
                        self.group_walk(order, true, &name[..n], part_index)?;
                    }
                }
            }
        }
        if self.options.compartment {
            let mut k = 0;
            while k < order.length() {
                let index = self.get_u32(order, k)?;
                k += 1;
                let o = self.object(index)?;
                let reader = self.reader(&o)?;
                let names = self.elf_section(&o, &reader, o.names)?;
                let mut i = 1;
                while i < o.section_count {
                    let part_index = o.parts as u32 + i;
                    i += 1;
                    let p = self.part(part_index)?;
                    if p.special() || !p.live() || p.output != NONE {
                        continue;
                    }
                    let mut name = [0u8; NAME];
                    let n = self.elf_name(&o, &reader, &names, p.name, &mut name)?;
                    if &name[..n] == b".compartment_entries"
                        || name[..n].starts_with(b".compartment_entries.")
                    {
                        self.group_walk(order, true, &name[..n], part_index)?;
                    }
                }
            }
        }
        if self.options.image != Image::Relocatable {
            self.group_sorted(order, Some(b".init_array.*"), true)?;
            self.group_sorted(order, Some(b".fini_array.*"), true)?;
        }
        if !self.options.compartment && self.listed_any(crate::options::GROUP)? {
            self.group_explicit(order)?;
        }
        self.group_walk(order, false, &[], NONE)?;
        if !self.listed_any(crate::options::SORT)? {
            return Ok(());
        }
        self.group_sorted(order, None, false)
    }

    fn group_one(&mut self, part_index: u32, name: &[u8]) -> Result<(), Stop> {
        let p = self.part(part_index)?;
        if p.special() || !p.live() || p.output != NONE {
            return Ok(());
        }
        if name == b".note.GNU-stack" {
            return Ok(());
        }
        if self.listed(crate::options::DISCARD, name)? {
            return Ok(());
        }
        if p.kind == SectionType::RiscvAttributes.number() {
            if self.layout.attributes_taken {
                return Ok(());
            }
            self.layout.attributes_taken = true;
        }
        if name == cap_common_elf::note::Note::SECTION {
            if self.layout.note_taken {
                return Ok(());
            }
            self.layout.note_taken = true;
        }
        let mut out = [0u8; NAME];
        let g = if self.options.compartment {
            crate::cheriot::compartment_group(name, &mut out)
        } else if let Some(l) = self.grouped_by_flag(name, &mut out)? {
            l
        } else {
            group(name, self.options.image, &mut out)
        };
        let make = Section::new(p.kind, p.flags & !Flags::GROUP, p.align, INPUTS);
        let id = self.output_section(&out[..g], &make)?;
        let mut s = self.section(id)?;
        if p.kind == SectionType::InitArray.number()
            || p.kind == SectionType::FiniArray.number()
            || p.kind == SectionType::PreinitArray.number()
            || p.kind == SectionType::Note.number()
        {
            s.kind = p.kind;
        }
        if s.entry_size == 0 && p.flags & Flags::MERGE != 0 {
            let o = self.object(p.object)?;
            let reader = self.reader(&o)?;
            let sec_idx = part_index - o.parts as u32;
            let section = self.elf_section(&o, &reader, sec_idx)?;
            s.entry_size = section.entry_size;
        }
        self.set_section(id, &s)?;
        self.add_to_section(id, part_index)
    }

    fn sort_item_get(
        system: &mut cap_common::system::system::System,
        items: &mut Store,
        idx: u64,
    ) -> Result<(u64, usize, u32), ()> {
        let mut b = [0u8; 16];
        if items.get(system, idx, &mut b).is_err() {
            return Err(());
        }
        let off = u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
        let len = u32::from_le_bytes([b[8], b[9], b[10], b[11]]) as usize;
        let part = u32::from_le_bytes([b[12], b[13], b[14], b[15]]);
        Ok((off, len, part))
    }

    fn sort_item_set(
        system: &mut cap_common::system::system::System,
        items: &mut Store,
        idx: u64,
        off: u64,
        len: usize,
        part: u32,
    ) -> Result<(), ()> {
        let mut b = [0u8; 16];
        b[0..8].copy_from_slice(&off.to_le_bytes());
        b[8..12].copy_from_slice(&(len as u32).to_le_bytes());
        b[12..16].copy_from_slice(&part.to_le_bytes());
        match items.set(system, idx, &b) {
            Ok(()) => Ok(()),
            Err(_) => Err(()),
        }
    }

    fn sort_item_gt(
        system: &mut cap_common::system::system::System,
        items: &mut Store,
        names: &mut cap_common::text::bytes::Bytes,
        i: u64,
        j: u64,
    ) -> Result<bool, ()> {
        let (oa, la, pa) = Linker::sort_item_get(system, items, i)?;
        let (ob, lb, pb) = Linker::sort_item_get(system, items, j)?;
        let mut ba = [0u8; NAME];
        let mut bb = [0u8; NAME];
        let na = match names.copy(system, oa, &mut ba[..la]) {
            Ok(v) => v,
            Err(_) => return Err(()),
        };
        let nb = match names.copy(system, ob, &mut bb[..lb]) {
            Ok(v) => v,
            Err(_) => return Err(()),
        };
        Ok(after(&ba[..na], pa, &bb[..nb], pb))
    }

    fn sort_sift_down(
        system: &mut cap_common::system::system::System,
        items: &mut Store,
        names: &mut cap_common::text::bytes::Bytes,
        mut root: u64,
        end: u64,
    ) -> Result<(), ()> {
        loop {
            let left = root * 2 + 1;
            if left >= end {
                break;
            }
            let mut swap = root;
            if Linker::sort_item_gt(system, items, names, left, swap)? {
                swap = left;
            }
            let right = left + 1;
            if right < end && Linker::sort_item_gt(system, items, names, right, swap)? {
                swap = right;
            }
            if swap == root {
                break;
            }
            let a = Linker::sort_item_get(system, items, root)?;
            let b = Linker::sort_item_get(system, items, swap)?;
            Linker::sort_item_set(system, items, root, b.0, b.1, b.2)?;
            Linker::sort_item_set(system, items, swap, a.0, a.1, a.2)?;
            root = swap;
        }
        Ok(())
    }

    fn group_sorted(
        &mut self,
        order: &mut Store,
        pat: Option<&[u8]>,
        force: bool,
    ) -> Result<(), Stop> {
        let mut items = match Store::new(
            &mut self.system,
            &self.directory[..self.directory_length],
            16,
            self.pages,
        ) {
            Ok(s) => s,
            Err(_) => return Err(self.window()),
        };
        let mut names_buf = match cap_common::text::bytes::Bytes::new(
            &mut self.system,
            &self.directory[..self.directory_length],
            self.pages,
        ) {
            Ok(b) => b,
            Err(_) => {
                items.finish(&mut self.system);
                return Err(self.window());
            }
        };
        let mut k = 0;
        while k < order.length() {
            let index = match self.get_u32(order, k) {
                Ok(v) => v,
                Err(e) => {
                    items.finish(&mut self.system);
                    names_buf.finish(&mut self.system);
                    return Err(e);
                }
            };
            k += 1;
            let o = match self.object(index) {
                Ok(v) => v,
                Err(e) => {
                    items.finish(&mut self.system);
                    names_buf.finish(&mut self.system);
                    return Err(e);
                }
            };
            let reader = match self.reader(&o) {
                Ok(v) => v,
                Err(e) => {
                    items.finish(&mut self.system);
                    names_buf.finish(&mut self.system);
                    return Err(e);
                }
            };
            let names = match self.elf_section(&o, &reader, o.names) {
                Ok(v) => v,
                Err(e) => {
                    items.finish(&mut self.system);
                    names_buf.finish(&mut self.system);
                    return Err(e);
                }
            };
            let mut i = 1;
            while i < o.section_count {
                let part_index = o.parts as u32 + i;
                i += 1;
                let p = match self.part(part_index) {
                    Ok(v) => v,
                    Err(e) => {
                        items.finish(&mut self.system);
                        names_buf.finish(&mut self.system);
                        return Err(e);
                    }
                };
                if p.special() || !p.live() || p.output != NONE {
                    continue;
                }
                let mut name = [0u8; NAME];
                let n = match self.elf_name(&o, &reader, &names, p.name, &mut name) {
                    Ok(v) => v,
                    Err(e) => {
                        items.finish(&mut self.system);
                        names_buf.finish(&mut self.system);
                        return Err(e);
                    }
                };
                if let Some(p_pat) = pat
                    && !crate::options::matches(p_pat, &name[..n])
                {
                    continue;
                }
                let is_sort = if force {
                    true
                } else {
                    match self.listed(crate::options::SORT, &name[..n]) {
                        Ok(v) => v,
                        Err(e) => {
                            items.finish(&mut self.system);
                            names_buf.finish(&mut self.system);
                            return Err(e);
                        }
                    }
                };
                if !is_sort {
                    continue;
                }
                let is_disc = match self.listed(crate::options::DISCARD, &name[..n]) {
                    Ok(v) => v,
                    Err(e) => {
                        items.finish(&mut self.system);
                        names_buf.finish(&mut self.system);
                        return Err(e);
                    }
                };
                if is_disc {
                    continue;
                }
                let off = names_buf.length();
                if names_buf.add(&mut self.system, &name[..n]).is_err() {
                    items.finish(&mut self.system);
                    names_buf.finish(&mut self.system);
                    return Err(self.window());
                }
                let mut b = [0u8; 16];
                b[0..8].copy_from_slice(&off.to_le_bytes());
                b[8..12].copy_from_slice(&(n as u32).to_le_bytes());
                b[12..16].copy_from_slice(&part_index.to_le_bytes());
                if items.add(&mut self.system, &b).is_err() {
                    items.finish(&mut self.system);
                    names_buf.finish(&mut self.system);
                    return Err(self.window());
                }
            }
        }
        let count = items.length();
        if count > 1 {
            let mut start = count / 2;
            while start > 0 {
                start -= 1;
                if Linker::sort_sift_down(
                    &mut self.system,
                    &mut items,
                    &mut names_buf,
                    start,
                    count,
                )
                .is_err()
                {
                    items.finish(&mut self.system);
                    names_buf.finish(&mut self.system);
                    return Err(self.window());
                }
            }
            let mut end = count;
            while end > 1 {
                end -= 1;
                let a = match Linker::sort_item_get(&mut self.system, &mut items, 0) {
                    Ok(v) => v,
                    Err(()) => {
                        items.finish(&mut self.system);
                        names_buf.finish(&mut self.system);
                        return Err(self.window());
                    }
                };
                let b = match Linker::sort_item_get(&mut self.system, &mut items, end) {
                    Ok(v) => v,
                    Err(()) => {
                        items.finish(&mut self.system);
                        names_buf.finish(&mut self.system);
                        return Err(self.window());
                    }
                };
                if Linker::sort_item_set(&mut self.system, &mut items, 0, b.0, b.1, b.2).is_err()
                    || Linker::sort_item_set(&mut self.system, &mut items, end, a.0, a.1, a.2)
                        .is_err()
                    || Linker::sort_sift_down(&mut self.system, &mut items, &mut names_buf, 0, end)
                        .is_err()
                {
                    items.finish(&mut self.system);
                    names_buf.finish(&mut self.system);
                    return Err(self.window());
                }
            }
        }
        let mut idx = 0u64;
        while idx < count {
            let (off, len, part_index) =
                match Linker::sort_item_get(&mut self.system, &mut items, idx) {
                    Ok(v) => v,
                    Err(()) => {
                        items.finish(&mut self.system);
                        names_buf.finish(&mut self.system);
                        return Err(self.window());
                    }
                };
            let mut name = [0u8; NAME];
            let n = match names_buf.copy(&mut self.system, off, &mut name[..len]) {
                Ok(v) => v,
                Err(_) => {
                    items.finish(&mut self.system);
                    names_buf.finish(&mut self.system);
                    return Err(self.window());
                }
            };
            if let Err(e) = self.group_one(part_index, &name[..n]) {
                items.finish(&mut self.system);
                names_buf.finish(&mut self.system);
                return Err(e);
            }
            idx += 1;
        }
        items.finish(&mut self.system);
        names_buf.finish(&mut self.system);
        Ok(())
    }

    fn group_walk(
        &mut self,
        order: &mut Store,
        sorted: bool,
        only_name: &[u8],
        only: u32,
    ) -> Result<(), Stop> {
        let first = if sorted {
            [NONE; 2]
        } else {
            self.handler_parts()?
        };
        let mut k = 0;
        while k < order.length() {
            let index = self.get_u32(order, k)?;
            k += 1;
            let o = self.object(index)?;
            if sorted && (only < o.parts as u32 || only >= o.parts as u32 + o.section_count) {
                continue;
            }
            let reader = self.reader(&o)?;
            let names = self.elf_section(&o, &reader, o.names)?;
            let mut i = 1;
            while i < o.section_count {
                let part_index = o.parts as u32 + i;
                i += 1;
                if sorted && part_index != only {
                    continue;
                }
                if part_index == first[0] || part_index == first[1] {
                    continue;
                }
                let p = self.part(part_index)?;
                if p.special() || !p.live() || p.output != NONE {
                    continue;
                }
                let mut name = [0u8; NAME];
                let n = if sorted {
                    name[..only_name.len()].copy_from_slice(only_name);
                    only_name.len()
                } else {
                    self.elf_name(&o, &reader, &names, p.name, &mut name)?
                };
                let name = &name[..n];
                if name == b".note.GNU-stack" {
                    continue;
                }
                if self.listed(crate::options::DISCARD, name)? {
                    continue;
                }
                if !sorted && self.listed(crate::options::SORT, name)? {
                    continue;
                }
                if p.kind == SectionType::RiscvAttributes.number() {
                    if self.layout.attributes_taken {
                        continue;
                    }
                    self.layout.attributes_taken = true;
                }
                if name == cap_common_elf::note::Note::SECTION {
                    if self.layout.note_taken {
                        continue;
                    }
                    self.layout.note_taken = true;
                }
                let mut out = [0u8; NAME];
                let g = if self.options.compartment {
                    crate::cheriot::compartment_group(name, &mut out)
                } else if let Some(l) = self.grouped_by_flag(name, &mut out)? {
                    l
                } else {
                    group(name, self.options.image, &mut out)
                };
                let make = Section::new(p.kind, p.flags & !Flags::GROUP, p.align, INPUTS);
                let id = self.output_section(&out[..g], &make)?;
                let mut s = self.section(id)?;
                if p.kind == SectionType::InitArray.number()
                    || p.kind == SectionType::FiniArray.number()
                    || p.kind == SectionType::PreinitArray.number()
                    || p.kind == SectionType::Note.number()
                {
                    s.kind = p.kind;
                }
                if s.entry_size == 0 && p.flags & Flags::MERGE != 0 {
                    let section = self.elf_section(&o, &reader, i - 1)?;
                    s.entry_size = section.entry_size;
                }
                self.set_section(id, &s)?;
                self.add_to_section(id, part_index)?;
            }
        }
        Ok(())
    }

    pub fn grouped_by_flag(&mut self, name: &[u8], out: &mut [u8]) -> Result<Option<usize>, Stop> {
        let mut e = 0;
        while e < self.options.list.length() {
            let entry = match self.options.get(&mut self.system, e) {
                Some(x) => x,
                None => return Err(self.window()),
            };
            e += 1;
            if entry.kind != crate::options::GROUP {
                continue;
            }
            let mut pat = [0u8; NAME];
            let pl = self
                .options
                .copy(&mut self.system, entry.name, entry.name_length, &mut pat);
            if crate::options::matches(&pat[..pl], name) {
                let mut dst = [0u8; NAME];
                let dl =
                    self.options
                        .copy(&mut self.system, entry.text, entry.text_length, &mut dst);
                let l = copy(out, &dst[..dl]);
                return Ok(Some(l));
            }
        }
        Ok(None)
    }

    fn group_explicit(&mut self, order: &mut Store) -> Result<(), Stop> {
        let mut e = 0;
        while e < self.options.list.length() {
            let entry = match self.options.get(&mut self.system, e) {
                Some(x) => x,
                None => return Err(self.window()),
            };
            e += 1;
            if entry.kind != crate::options::GROUP {
                continue;
            }
            let mut pat = [0u8; NAME];
            let pl = self
                .options
                .copy(&mut self.system, entry.name, entry.name_length, &mut pat);
            let mut k = 0;
            while k < order.length() {
                let index = self.get_u32(order, k)?;
                k += 1;
                let o = self.object(index)?;
                let reader = self.reader(&o)?;
                let names = self.elf_section(&o, &reader, o.names)?;
                let mut i = 1;
                while i < o.section_count {
                    let part_index = o.parts as u32 + i;
                    i += 1;
                    let p = self.part(part_index)?;
                    if p.special() || !p.live() || p.output != NONE {
                        continue;
                    }
                    let mut name = [0u8; NAME];
                    let n = self.elf_name(&o, &reader, &names, p.name, &mut name)?;
                    if !crate::options::matches(&pat[..pl], &name[..n])
                        || self.listed(crate::options::DISCARD, &name[..n])?
                        || self.listed(crate::options::SORT, &name[..n])?
                    {
                        continue;
                    }
                    self.group_one(part_index, &name[..n])?;
                }
            }
            if !self.listed_any(crate::options::SORT)? {
                continue;
            }
            self.group_sorted(order, Some(&pat[..pl]), false)?;
        }
        Ok(())
    }

    pub fn listed(&mut self, kind: u8, name: &[u8]) -> Result<bool, Stop> {
        let mut e = 0;
        while e < self.options.list.length() {
            let entry = match self.options.get(&mut self.system, e) {
                Some(x) => x,
                None => return Err(self.window()),
            };
            e += 1;
            if entry.kind != kind {
                continue;
            }
            let mut pattern = [0u8; NAME];
            let n = self.options.copy(
                &mut self.system,
                entry.name,
                entry.name_length,
                &mut pattern,
            );
            if crate::options::matches(&pattern[..n], name) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn load_address(&mut self, id: u32) -> Result<Option<u64>, Stop> {
        let mut e = 0;
        while e < self.options.list.length() {
            let entry = match self.options.get(&mut self.system, e) {
                Some(x) => x,
                None => return Err(self.window()),
            };
            e += 1;
            if entry.kind != crate::options::LOAD {
                continue;
            }
            let mut name = [0u8; NAME];
            let n = self
                .options
                .copy(&mut self.system, entry.name, entry.name_length, &mut name);
            if let Ok(Some(found)) = self.section_names.find(&mut self.system, &name[..n])
                && found.index == id
            {
                return Ok(Some(entry.value));
            }
        }
        Ok(None)
    }

    fn listed_any(&mut self, kind: u8) -> Result<bool, Stop> {
        let mut e = 0;
        while e < self.options.list.length() {
            match self.options.get(&mut self.system, e) {
                Some(x) if x.kind == kind => return Ok(true),
                Some(_) => {}
                None => return Err(self.window()),
            }
            e += 1;
        }
        Ok(false)
    }

    fn place_commons(&mut self) -> Result<(), Stop> {
        let mut size = 0u64;
        let mut align = 1u64;
        let mut any = false;
        let part_index = self.parts.length() as u32;
        let mut id = 0;
        while id < self.symbols.length() {
            let mut g = self.global(id)?;
            if g.def == COMMON {
                let a = if g.align == 0 { 1 } else { g.align };
                size = align_up(size, a);
                g.value = size;
                g.section = part_index;
                size += g.size;
                if a > align {
                    align = a;
                }
                any = true;
                self.set_global(id, &g)?;
            }
            id += 1;
        }
        if !any {
            return Ok(());
        }
        let mut p = Part::new(NONE);
        p.kind = 8;
        p.flags = 3;
        p.size = size;
        p.align = align;
        p.state = LIVE;
        p.synthetic = COMMONS;
        let index = self.add_part(&p)?;
        let make = Section::new(
            SectionType::Nobits.number(),
            Flags::ALLOC | Flags::WRITE,
            align,
            INPUTS,
        );
        let out = self.output_section(b".bss", &make)?;
        self.add_to_section(out, index)
    }

    pub fn define(&mut self) -> Result<(), Stop> {
        let mut failed = false;
        let mut pass = 0u8;
        while pass < 2 {
            let mut e = 0;
            while e < self.options.list.length() {
                let entry = match self.options.get(&mut self.system, e) {
                    Some(x) => x,
                    None => return Err(self.window()),
                };
                e += 1;
                if entry.kind != DEFINE {
                    continue;
                }
                let mut name = [0u8; NAME];
                let n =
                    self.options
                        .copy(&mut self.system, entry.name, entry.name_length, &mut name);
                let dir = self.dir();
                let id = match self.symbols.add(
                    &mut self.system,
                    &dir[..self.directory_length],
                    &name[..n],
                ) {
                    Some(id) => id,
                    None => return Err(self.window()),
                };
                let mut g = self.global(id)?;
                if pass == 1 && g.def != UNDEFINED {
                    continue;
                }
                g.binding = 1;
                g.object = NONE;
                if entry.numeric {
                    g.def = ABSOLUTE;
                    g.value = entry.value;
                    g.section = Symbol::ABSOLUTE;
                } else {
                    let mut other = [0u8; NAME];
                    let mut l = self.options.copy(
                        &mut self.system,
                        entry.text,
                        entry.text_length,
                        &mut other,
                    );
                    if self.options.compartment && &name[..n] == b"__compartment_pcc_start" {
                        let has_keys = match self
                            .section_names
                            .find(&mut self.system, b".compartment_sealing_keys")
                        {
                            Ok(Some(_)) => true,
                            _ => false,
                        };
                        if has_keys {
                            let alt = b"__start_.compartment_sealing_keys";
                            other[..alt.len()].copy_from_slice(alt);
                            l = alt.len();
                        }
                    }
                    if name[..n] == other[..l] {
                        if let Some(at) = self.provided(&name[..n])? {
                            g.def = LINKER;
                            g.at = at;
                            g.binding = 1;
                            g.visibility = 2;
                            self.set_global(id, &g)?;
                        }
                        continue;
                    }
                    let mut minus_at = None;
                    let mut plus_at = None;
                    let mut si = 1usize;
                    while si + 1 < l {
                        if other[si] == b'-' && minus_at.is_none() {
                            minus_at = Some(si);
                        } else if other[si] == b'+' && plus_at.is_none() {
                            plus_at = Some(si);
                        }
                        si += 1;
                    }
                    if let Some(mi) = minus_at
                        && let Some(off) = crate::options::number(&other[mi + 1..l])
                        && let Some(lhs) = self.resolve_define_target(&other[..mi])?
                    {
                        g.def = LINKER;
                        g.at = ALIAS;
                        g.section = lhs;
                        g.value = 0u64.wrapping_sub(off);
                    } else if let Some(mi) = minus_at
                        && let Some(lhs) = self.resolve_define_target(&other[..mi])?
                        && let Some(rhs) = self.resolve_define_target(&other[mi + 1..l])?
                    {
                        g.def = LINKER;
                        g.at = DIFF;
                        g.section = lhs;
                        g.value = rhs as u64;
                    } else if let Some(pi) = plus_at
                        && let Some(off) = crate::options::number(&other[pi + 1..l])
                        && let Some(lhs) = self.resolve_define_target(&other[..pi])?
                    {
                        g.def = LINKER;
                        g.at = ALIAS;
                        g.section = lhs;
                        g.value = off;
                    } else if let Some(target) = self.resolve_define_target(&other[..l])? {
                        g.def = LINKER;
                        g.at = ALIAS;
                        g.section = target;
                        g.value = 0;
                    } else if pass == 0 {
                        continue;
                    } else if g.refs != 0 {
                        self.error(
                            b"K001",
                            &[b"`", &other[..l], b"`, named by --define ", &name[..n]],
                        );
                        failed = true;
                    } else {
                        continue;
                    }
                }
                self.set_global(id, &g)?;
            }
            pass += 1;
        }
        if self.options.image == Image::Relocatable {
            if self.options.compartment {
                let mut id = 0;
                while id < self.symbols.length() {
                    let mut g = self.global(id)?;
                    if g.def == UNDEFINED && g.refs != 0 {
                        let mut name = [0u8; NAME];
                        let n = self.symbols.name(&mut self.system, id, &mut name);
                        let s = &name[..n];
                        if (s == b"__init_array_start" || s == b"__init_array_end")
                            && let Some(at) = self.provided(s)?
                        {
                            g.def = LINKER;
                            g.at = at;
                            g.binding = 1;
                            g.visibility = 2;
                            self.set_global(id, &g)?;
                        }
                    }
                    id += 1;
                }
            }
            return if failed { Err(Stop) } else { Ok(()) };
        }
        let mut id = 0;
        while id < self.symbols.length() {
            let mut g = self.global(id)?;
            if g.def == UNDEFINED && g.refs != 0 {
                let mut name = [0u8; NAME];
                let n = self.symbols.name(&mut self.system, id, &mut name);
                if let Some(at) = self.provided(&name[..n])? {
                    g.def = LINKER;
                    g.at = at;
                    g.binding = 1;
                    g.visibility = 2;
                    self.set_global(id, &g)?;
                }
            }
            id += 1;
        }
        if failed { Err(Stop) } else { Ok(()) }
    }

    pub fn linker_section(&mut self, id: u32) -> Result<Option<u32>, Stop> {
        let mut at = id;
        let mut g = self.global(at)?;
        if g.def == LINKER && g.at == ALIAS {
            at = g.section;
            g = self.global(at)?;
            if g.def != LINKER {
                return Ok(Some(self.global_section(at)?));
            }
        }
        if g.def != LINKER || (g.at != START && g.at != END) {
            return Ok(None);
        }
        let mut name = [0u8; NAME];
        let n = self.symbols.name(&mut self.system, at, &mut name);
        match self.provided_section(&name[..n]) {
            Some(s) => Ok(Some(self.section(s)?.index)),
            None => Ok(None),
        }
    }

    fn provided(&mut self, name: &[u8]) -> Result<Option<u32>, Stop> {
        let dynamic = self.has_dynamic();
        let at = match name {
            b"__global_pointer$" => GP,
            b"_GLOBAL_OFFSET_TABLE_" => START,
            b"_DYNAMIC" => {
                if dynamic {
                    START
                } else {
                    ZERO
                }
            }
            b"__bss_start" => BSS_START,
            b"_edata" | b"edata" => DATA_END,
            b"_end" | b"end" | b"__end" => ALL_END,
            b"_etext" | b"etext" | b"__etext" => END,
            b"__init_array_start" | b"__fini_array_start" | b"__preinit_array_start" => START,
            b"__init_array_end" | b"__fini_array_end" | b"__preinit_array_end" => END,
            b"__rela_iplt_start" | b"__rela_iplt_end" => ZERO,
            b"__cap_tls_start" => TLS_START,
            b"__start___cap_relocs" if self.capabilities() => START,
            b"__stop___cap_relocs" if self.capabilities() => END,
            _ => {
                let (prefix, kind) = if name.len() > 8 && &name[..8] == b"__start_" {
                    (8, START)
                } else if name.len() > 7 && &name[..7] == b"__stop_" {
                    (7, END)
                } else {
                    return Ok(None);
                };
                let sec = &name[prefix..];
                if let Ok(Some(_)) = self.section_names.find(&mut self.system, sec) {
                    return Ok(Some(kind));
                }
                if self.declared_output_section(sec)? {
                    let make =
                        Section::new(SectionType::Progbits.number(), Flags::ALLOC, 1, INPUTS);
                    self.output_section(sec, &make)?;
                    return Ok(Some(kind));
                }
                return Ok(None);
            }
        };
        Ok(Some(at))
    }

    fn provided_section(&mut self, name: &[u8]) -> Option<u32> {
        let sec: &[u8] = match name {
            b"_GLOBAL_OFFSET_TABLE_" => b".got",
            b"_DYNAMIC" => b".dynamic",
            b"_etext" | b"etext" | b"__etext" => b".text",
            b"__init_array_start" | b"__init_array_end" => b".init_array",
            b"__fini_array_start" | b"__fini_array_end" => b".fini_array",
            b"__preinit_array_start" | b"__preinit_array_end" => b".preinit_array",
            _ => {
                if name.len() > 8 && &name[..8] == b"__start_" {
                    &name[8..]
                } else if name.len() > 7 && &name[..7] == b"__stop_" {
                    &name[7..]
                } else {
                    return None;
                }
            }
        };
        match self.section_names.find(&mut self.system, sec) {
            Ok(Some(n)) => Some(n.index),
            _ => None,
        }
    }

    pub fn make_sections(&mut self, slots: &Slots) -> Result<(), Stop> {
        let image = self.options.image;
        if image == Image::Relocatable {
            return Ok(());
        }
        let bits = self.bits;
        let word = (bits / 8) as u64;
        let rela = Relocation::size(bits) as u64;
        let dynamic = self.has_dynamic();
        if self.options.dynamic_linker_length > 0 {
            let mut s = Section::new(SectionType::Progbits.number(), Flags::ALLOC, 1, INTERP);
            s.size = self.options.dynamic_linker_length as u64 + 1;
            self.layout.interp = self.output_section(b".interp", &s)?;
        }
        if image != Image::Raw
            && let Ok(Some(eh_found)) = self.section_names.find(&mut self.system, b".eh_frame")
        {
            let fdes = self.count_eh_fdes(eh_found.index)?;
            if fdes > 0 {
                self.layout.eh_frame_fdes = fdes;
                let mut s = Section::new(
                    SectionType::Progbits.number(),
                    Flags::ALLOC,
                    4,
                    EH_FRAME_HDR,
                );
                s.size = 12 + 8 * fdes as u64;
                self.layout.eh_frame_hdr = self.output_section(b".eh_frame_hdr", &s)?;
            }
        }
        if slots.resolver {
            let mut p = Part::new(NONE);
            p.kind = 1;
            p.flags = 6;
            p.size = 8;
            p.align = 4;
            p.state = LIVE;
            p.synthetic = RESOLVER;
            let index = self.add_part(&p)?;
            let make = Section::new(
                SectionType::Progbits.number(),
                Flags::ALLOC | Flags::EXECUTE,
                4,
                INPUTS,
            );
            let out = self.output_section(b".text", &make)?;
            self.add_to_section(out, index)?;
            self.layout.resolver = index;
        }
        let got_wanted = match self
            .symbols
            .find(&mut self.system, b"_GLOBAL_OFFSET_TABLE_")
        {
            Some(id) => self.global(id)?.def == LINKER,
            None => false,
        };
        if dynamic {
            let mut s = Section::new(SectionType::Dynsym.number(), Flags::ALLOC, word, DYNSYM);
            s.entry_size = Symbol::size(bits) as u64;
            self.layout.dynsym = self.output_section(b".dynsym", &s)?;
            let s = Section::new(SectionType::Strtab.number(), Flags::ALLOC, 1, DYNSTR);
            self.layout.dynstr = self.output_section(b".dynstr", &s)?;
            let mut s = Section::new(SectionType::Hash.number(), Flags::ALLOC, word, HASH);
            s.entry_size = 4;
            self.layout.hash = self.output_section(b".hash", &s)?;
            let mut s = Section::new(SectionType::Rela.number(), Flags::ALLOC, word, RELA_DYN);
            s.entry_size = rela;
            s.size = slots.dynamic * rela;
            self.layout.rela_dyn = self.output_section(b".rela.dyn", &s)?;
            let mut existing = self.section(self.layout.rela_dyn)?;
            existing.kind = SectionType::Rela.number();
            existing.flags |= Flags::ALLOC;
            existing.align = word;
            existing.synthetic = RELA_DYN;
            existing.entry_size = rela;
            existing.size = slots.dynamic * rela;
            self.set_section(self.layout.rela_dyn, &existing)?;
            if slots.plt > 0 {
                let mut s = Section::new(
                    SectionType::Rela.number(),
                    Flags::ALLOC | Flags::INFO_LINK,
                    word,
                    RELA_PLT,
                );
                s.entry_size = rela;
                s.size = slots.dynamic_plt * rela;
                self.layout.rela_plt = self.output_section(b".rela.plt", &s)?;
            }
            let mut s = Section::new(
                SectionType::Dynamic.number(),
                Flags::ALLOC | Flags::WRITE,
                word,
                DYNAMIC,
            );
            s.entry_size = 2 * word;
            self.layout.dynamic = self.output_section(b".dynamic", &s)?;
        }
        if slots.words > 1 || got_wanted || dynamic {
            let align = if slots.capability { 2 * word } else { word };
            let mut s = Section::new(
                SectionType::Progbits.number(),
                Flags::ALLOC | Flags::WRITE,
                align,
                GOT,
            );
            s.size = slots.words as u64 * word;
            s.entry_size = word;
            self.layout.got = self.output_section(b".got", &s)?;
        }
        if slots.capabilities > 0 {
            let mut s = Section::new(
                SectionType::Progbits.number(),
                Flags::ALLOC,
                word,
                crate::section::CAP_RELOCS,
            );
            s.size = slots.capabilities * 5 * word;
            s.entry_size = 5 * word;
            self.output_section(b"__cap_relocs", &s)?;
        }
        if self.options.build_id && self.options.image != crate::image::Image::Raw {
            let mut s = Section::new(
                SectionType::Note.number(),
                Flags::ALLOC,
                4,
                crate::section::BUILD_ID,
            );
            s.size = 36;
            self.layout.build_id = self.output_section(b".note.gnu.build-id", &s)?;
        }
        if slots.plt > 0 {
            let mut s = Section::new(
                SectionType::Progbits.number(),
                Flags::ALLOC | Flags::EXECUTE,
                16,
                PLT,
            );
            s.size = 16 * slots.plt as u64;
            s.entry_size = 16;
            self.layout.plt = self.output_section(b".plt", &s)?;
            let mut s = Section::new(
                SectionType::Progbits.number(),
                Flags::ALLOC | Flags::WRITE,
                word,
                GOT_PLT,
            );
            s.size = (2 + slots.plt as u64) * word;
            s.entry_size = word;
            self.layout.got_plt = self.output_section(b".got.plt", &s)?;
        }
        Ok(())
    }

    pub fn order(&mut self) -> Result<(), Stop> {
        let mut e = 0;
        while e < self.options.list.length() {
            let entry = match self.options.get(&mut self.system, e) {
                Some(x) => x,
                None => return Err(self.window()),
            };
            e += 1;
            if entry.kind != crate::options::MIN_SIZE {
                continue;
            }
            let mut name = [0u8; NAME];
            let n = self
                .options
                .copy(&mut self.system, entry.name, entry.name_length, &mut name);
            let make = Section::new(
                SectionType::Progbits.number(),
                Flags::ALLOC | Flags::WRITE,
                1,
                INPUTS,
            );
            let id = self.output_section(&name[..n], &make)?;
            let mut s = self.section(id)?;
            s.flags |= Flags::WRITE;
            if entry.value > s.size {
                s.size = entry.value;
            }
            self.set_section(id, &s)?;
        }
        let count = self.sections.length() as u32;
        e = 0;
        while e < self.options.list.length() {
            let entry = match self.options.get(&mut self.system, e) {
                Some(x) => x,
                None => return Err(self.window()),
            };
            e += 1;
            if entry.kind != ALIGN && entry.kind != SECTION_START {
                continue;
            }
            let mut name = [0u8; NAME];
            let n = self
                .options
                .copy(&mut self.system, entry.name, entry.name_length, &mut name);
            if let Ok(Some(found)) = self.section_names.find(&mut self.system, &name[..n]) {
                let mut s = self.section(found.index)?;
                if entry.kind == ALIGN {
                    if entry.value > s.align {
                        s.align = entry.value;
                    }
                } else {
                    s.fixed = true;
                    s.start = entry.value;
                }
                self.set_section(found.index, &s)?;
            }
        }
        if let Some(start) = self.options.text_start
            && let Ok(Some(found)) = self.section_names.find(&mut self.system, b".text")
        {
            let mut s = self.section(found.index)?;
            s.fixed = true;
            s.start = start;
            self.set_section(found.index, &s)?;
        }
        let mut taken = 0u32;
        let mut last_key = 0u64;
        let mut first = true;
        while taken < count {
            let mut best = NONE;
            let mut best_key = u64::MAX;
            let mut id = 0;
            while id < count {
                let s = self.section(id)?;
                let key = ((self.rank(id, &s)? as u64) << 32) | id as u64;
                if (first || key > last_key) && key < best_key {
                    best = id;
                    best_key = key;
                }
                id += 1;
            }
            if best == NONE {
                break;
            }
            let mut b = [0u8; 4];
            Field::set(&mut b, 0, 4, best as u64);
            if self.layout.order.add(&mut self.system, &b).is_err() {
                return Err(self.window());
            }
            first = false;
            last_key = best_key;
            taken += 1;
        }
        Ok(())
    }

    fn rank(&mut self, id: u32, s: &Section) -> Result<u32, Stop> {
        let mut e = 0;
        let mut position = 0;
        let mut name = [0u8; NAME];
        let n = self.section_name(id, &mut name);
        while e < self.options.list.length() {
            let entry = match self.options.get(&mut self.system, e) {
                Some(x) => x,
                None => return Err(self.window()),
            };
            e += 1;
            if entry.kind != ORDER {
                continue;
            }
            let mut want = [0u8; NAME];
            let l = self
                .options
                .copy(&mut self.system, entry.name, entry.name_length, &mut want);
            if want[..l] == name[..n] {
                return Ok(position);
            }
            position += 1;
        }
        Ok(10000 + class(s))
    }

    fn resolve_define_target(&mut self, sym: &[u8]) -> Result<Option<u32>, Stop> {
        if let Some(target) = self.symbols.find(&mut self.system, sym) {
            return Ok(Some(target));
        }
        let at = match self.provided(sym)? {
            Some(at) => at,
            None => return Ok(None),
        };
        let dir = self.dir();
        let target = match self
            .symbols
            .add(&mut self.system, &dir[..self.directory_length], sym)
        {
            Some(id) => id,
            None => return Err(self.window()),
        };
        let mut t = self.global(target)?;
        if t.def == UNDEFINED {
            t.def = LINKER;
            t.at = at;
            t.binding = 1;
            t.visibility = 2;
            t.object = NONE;
            self.set_global(target, &t)?;
        }
        Ok(Some(target))
    }

    fn grouped_output_section_id(&mut self, id: u32) -> Result<bool, Stop> {
        let mut e = 0;
        while e < self.options.list.length() {
            let entry = match self.options.get(&mut self.system, e) {
                Some(x) => x,
                None => return Err(self.window()),
            };
            e += 1;
            if entry.kind == crate::options::GROUP {
                let mut want = [0u8; NAME];
                let l =
                    self.options
                        .copy(&mut self.system, entry.text, entry.text_length, &mut want);
                if let Ok(Some(found)) = self.section_names.find(&mut self.system, &want[..l])
                    && found.index == id
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn declared_output_section(&mut self, sec: &[u8]) -> Result<bool, Stop> {
        let mut e = 0;
        while e < self.options.list.length() {
            let entry = match self.options.get(&mut self.system, e) {
                Some(x) => x,
                None => return Err(self.window()),
            };
            e += 1;
            if entry.kind == ORDER {
                let mut want = [0u8; NAME];
                let l =
                    self.options
                        .copy(&mut self.system, entry.name, entry.name_length, &mut want);
                if &want[..l] == sec {
                    return Ok(true);
                }
            } else if entry.kind == crate::options::GROUP {
                let mut want = [0u8; NAME];
                let l =
                    self.options
                        .copy(&mut self.system, entry.text, entry.text_length, &mut want);
                if &want[..l] == sec {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub fn addresses(&mut self) -> Result<(), Stop> {
        let image = self.options.image;
        if image == Image::Relocatable {
            return Ok(());
        }
        let mut wanted = 1;
        let mut tries = 0;
        loop {
            let used = self.assign(wanted)?;
            if used == wanted || tries == 4 {
                break;
            }
            wanted = used;
            tries += 1;
        }
        self.check_overlap()
    }

    fn assign(&mut self, phnum: usize) -> Result<usize, Stop> {
        let image = self.options.image;
        let bits = self.bits;
        let headers = if image == Image::Raw {
            0
        } else {
            Header::size(bits) as u64 + phnum as u64 * Segment::size(bits) as u64
        };
        let base = if image.dynamic() { 0 } else { EXECUTABLE_BASE };
        let count = self.layout.order.length();
        let mut fixed_first = false;
        let mut k = 0;
        while k < count {
            let id = self.get_order(k)?;
            let s = self.section(id)?;
            if s.alloc() {
                fixed_first = s.fixed;
                break;
            }
            k += 1;
        }
        self.layout.headers = image != Image::Raw && !fixed_first;
        self.layout.segment_count = 0;
        self.layout.tls_start = 0;
        self.layout.tls_end = 0;
        let mut tls_align = 1u64;
        let mut tls_file_end = 0u64;
        let mut tls_seen = false;
        let mut address = base;
        let mut offset = headers;
        let mut open = false;
        let mut seg = Segment::new(Segment::LOAD, 0);
        let mut seg_nobits = false;
        if self.layout.headers {
            address = base + headers;
            open = true;
            let seg_flags = if self.options.single_load {
                Segment::READ | Segment::EXECUTE
            } else {
                Segment::READ
            };
            seg = Segment::new(Segment::LOAD, seg_flags);
            seg.address = base;
            seg.physical = base.wrapping_sub(self.options.load_offset);
            seg.offset = 0;
            seg.align = self.options.page_size;
            seg.file_size = headers;
            seg.memory_size = headers;
        }
        let mut first_alloc = true;
        k = 0;
        while k < count {
            let id = self.get_order(k)?;
            k += 1;
            let mut s = self.section(id)?;
            if !s.alloc() {
                continue;
            }
            let mut perm = Segment::READ;
            if s.flags & Flags::WRITE != 0 {
                perm |= Segment::WRITE;
            }
            if s.flags & Flags::EXECUTE != 0 {
                perm |= Segment::EXECUTE;
            }
            let tbss = s.nobits() && s.flags & Flags::TLS != 0;
            if s.size == 0 && !s.fixed {
                if open && self.grouped_output_section_id(id)? {
                    let mut nk = k;
                    while nk < count {
                        let nid = self.get_order(nk)?;
                        nk += 1;
                        let ns = self.section(nid)?;
                        if !ns.alloc() || (ns.size == 0 && !ns.fixed) {
                            continue;
                        }
                        let mut nperm = Segment::READ;
                        if ns.flags & Flags::WRITE != 0 {
                            nperm |= Segment::WRITE;
                        }
                        if ns.flags & Flags::EXECUTE != 0 {
                            nperm |= Segment::EXECUTE;
                        }
                        if !ns.fixed && nperm != seg.flags {
                            address = align_up(address, self.options.page_size);
                        }
                        break;
                    }
                }
                address = align_up(address, s.align);
                s.address = address;
                s.offset = if open && !s.nobits() && !seg_nobits {
                    seg.offset + (address - seg.address)
                } else {
                    offset
                };
                if !s.nobits() && s.offset > offset {
                    offset = s.offset;
                }
                s.segment = NONE;
                self.set_section(id, &s)?;
                continue;
            }
            let load = self.load_address(id)?;
            let mut fresh = !self.options.single_load && load.is_some() && !first_alloc;
            if self.options.single_load {
                address = align_up(address, s.align);
            } else if s.fixed {
                let at = align_up(address, s.align);
                if !open || s.start != at || (perm != seg.flags && !first_alloc) {
                    fresh = true;
                }
                address = s.start;
            } else if !open {
                fresh = true;
                address = align_up(address, s.align);
            } else if first_alloc && self.layout.headers {
                address = align_up(address, s.align);
            } else if perm != seg.flags || (seg_nobits && !s.nobits()) {
                fresh = true;
                address = align_up(align_up(address, self.options.page_size), s.align);
            } else {
                address = align_up(address, s.align);
            }
            if first_alloc && self.layout.headers && !fresh && !self.options.single_load {
                seg.flags = perm;
            }
            first_alloc = false;
            if fresh {
                if open {
                    self.push_segment(&seg)?;
                }
                offset += address.wrapping_sub(offset) & (self.options.page_size - 1);
                seg = Segment::new(Segment::LOAD, perm);
                seg.address = address;
                seg.physical = match load {
                    Some(at) => at,
                    None => address.wrapping_sub(self.options.load_offset),
                };
                seg.offset = offset;
                seg.align = self.options.page_size;
                open = true;
                seg_nobits = false;
            } else {
                offset = seg.offset + (address - seg.address);
            }
            s.address = address;
            s.offset = if s.nobits() {
                let f = seg.offset + seg.file_size;
                if f > offset { f } else { offset }
            } else {
                offset
            };
            s.segment = self.layout.segment_count as u32;
            if s.flags & Flags::TLS != 0 {
                if !tls_seen {
                    self.layout.tls_start = address;
                    tls_seen = true;
                }
                if address + s.size > self.layout.tls_end {
                    self.layout.tls_end = address + s.size;
                }
                if !s.nobits() {
                    tls_file_end = address + s.size;
                }
                if s.align > tls_align {
                    tls_align = s.align;
                }
            }
            if !tbss {
                let end = address.checked_add(s.size);
                address = match end {
                    Some(e) => e,
                    None => return Err(self.too_far(id)),
                };
                if s.nobits() {
                    seg_nobits = true;
                } else {
                    seg.file_size = address - seg.address;
                    offset = seg.offset + seg.file_size;
                }
                seg.memory_size = address - seg.address;
            }
            if bits == 32 && address > 0x1_0000_0000 {
                return Err(self.too_far(id));
            }
            self.set_section(id, &s)?;
        }
        if open {
            self.push_segment(&seg)?;
        }
        if self.layout.interp != NONE {
            let s = self.section(self.layout.interp)?;
            let mut it = Segment::new(Segment::INTERP, Segment::READ);
            it.address = s.address;
            it.physical = s.address;
            it.offset = s.offset;
            it.file_size = s.size;
            it.memory_size = s.size;
            it.align = 1;
            self.push_segment(&it)?;
        }
        if tls_seen {
            let min_tls_align = if self.capabilities() {
                (self.bits as u64 / 8) * 2
            } else {
                1
            };
            let mut t = Segment::new(Segment::TLS, Segment::READ);
            t.address = self.layout.tls_start;
            t.physical = t.address;
            t.memory_size = self.layout.tls_end - t.address;
            t.file_size = tls_file_end.saturating_sub(t.address);
            t.align = if tls_align < min_tls_align {
                min_tls_align
            } else {
                tls_align
            };
            let first_tls = self.first_with(Flags::TLS)?;
            t.offset = match first_tls {
                Some(s) => s.offset,
                None => 0,
            };
            self.push_segment(&t)?;
        }
        if self.has_dynamic() && self.layout.dynamic != NONE {
            let s = self.section(self.layout.dynamic)?;
            let mut d = Segment::new(Segment::DYNAMIC, Segment::READ | Segment::WRITE);
            d.address = s.address;
            d.physical = s.address;
            d.offset = s.offset;
            d.file_size = s.size;
            d.memory_size = s.size;
            d.align = s.align;
            self.push_segment(&d)?;
        }
        if self.layout.eh_frame_hdr != NONE {
            let s = self.section(self.layout.eh_frame_hdr)?;
            let mut eh = Segment::new(Segment::GNU_EH_FRAME, Segment::READ);
            eh.address = s.address;
            eh.physical = s.address;
            eh.offset = s.offset;
            eh.file_size = s.size;
            eh.memory_size = s.size;
            eh.align = s.align;
            self.push_segment(&eh)?;
        }
        if image != Image::Raw && !self.options.single_load {
            let mut st = Segment::new(Segment::GNU_STACK, Segment::READ | Segment::WRITE);
            st.align = 16;
            self.push_segment(&st)?;
        }
        Ok(self.layout.segment_count)
    }

    fn first_with(&mut self, flag: u64) -> Result<Option<Section>, Stop> {
        let count = self.layout.order.length();
        let mut k = 0;
        while k < count {
            let id = self.get_order(k)?;
            let s = self.section(id)?;
            if s.alloc() && s.flags & flag != 0 {
                return Ok(Some(s));
            }
            k += 1;
        }
        Ok(None)
    }

    fn push_segment(&mut self, seg: &Segment) -> Result<(), Stop> {
        if self.layout.segment_count == SEGMENTS {
            return Err(self.error(b"R010", &[b"more than 64 segments"]));
        }
        self.layout.segments[self.layout.segment_count] = *seg;
        self.layout.segment_count += 1;
        Ok(())
    }

    fn too_far(&mut self, id: u32) -> Stop {
        let mut name = [0u8; NAME];
        let n = self.section_name(id, &mut name);
        self.error(b"K003", &[&name[..n], b": placed beyond the address space"])
    }

    fn check_overlap(&mut self) -> Result<(), Stop> {
        let n = self.layout.segment_count;
        let mut i = 0;
        while i < n {
            let a = self.layout.segments[i];
            let mut j = i + 1;
            while j < n {
                let b = self.layout.segments[j];
                let both = a.kind == Segment::LOAD && b.kind == Segment::LOAD;
                if both
                    && a.memory_size > 0
                    && b.memory_size > 0
                    && a.address < b.address + b.memory_size
                    && b.address < a.address + a.memory_size
                {
                    let mut x = [0u8; 18];
                    let xn = hex(a.address, b"0x", &mut x);
                    let mut y = [0u8; 18];
                    let yn = hex(b.address, b"0x", &mut y);
                    return Err(self.error(
                        b"K003",
                        &[b"segments at ", &x[..xn], b" and ", &y[..yn], b" overlap"],
                    ));
                }
                j += 1;
            }
            i += 1;
        }
        Ok(())
    }

    pub fn get_order(&mut self, k: u64) -> Result<u32, Stop> {
        let mut b = [0u8; 4];
        if self.layout.order.get(&mut self.system, k, &mut b).is_err() {
            return Err(self.window());
        }
        Ok(Field::get(&b, 0, 4) as u32)
    }

    pub fn part_address(&mut self, index: u32) -> Result<u64, Stop> {
        let p = self.part(index)?;
        if p.output == NONE {
            return Ok(0);
        }
        let s = self.section(p.output)?;
        Ok(s.address + p.at)
    }

    pub fn local_address(&mut self, o: &crate::object::Object, s: &Symbol) -> Result<u64, Stop> {
        if s.section == Symbol::ABSOLUTE {
            return Ok(s.value);
        }
        if s.section == Symbol::UNDEFINED || s.section >= o.section_count {
            return Ok(0);
        }
        let part = o.parts as u32 + s.section;
        if let Some((new_part, new_off)) =
            self.merged
                .lookup_offset(&mut self.system, part, s.value)
        {
            return Ok(self.part_address(new_part)?.wrapping_add(new_off));
        }
        let base = self.part_address(part)?;
        let shift = self.shift(part, s.value)?;
        Ok(base.wrapping_add(s.value).wrapping_sub(shift))
    }

    pub fn local_address_plus(
        &mut self,
        o: &crate::object::Object,
        s: &Symbol,
        addend: u64,
    ) -> Result<u64, Stop> {
        if s.kind != Symbol::SECTION
            || s.section == Symbol::ABSOLUTE
            || s.section == Symbol::UNDEFINED
            || s.section >= o.section_count
        {
            return self.local_address(o, s);
        }
        let part = o.parts as u32 + s.section;
        let at = s.value.wrapping_add(addend);
        if let Some((new_part, new_off)) = self.merged.lookup_offset(&mut self.system, part, at) {
            return Ok(self
                .part_address(new_part)?
                .wrapping_add(new_off)
                .wrapping_sub(addend));
        }
        let base = self.part_address(part)?;
        let shift = self.shift(part, at)?;
        Ok(base
            .wrapping_add(at)
            .wrapping_sub(shift)
            .wrapping_sub(addend))
    }

    pub fn symbol_addresses(&mut self) -> Result<(), Stop> {
        let count = self.symbols.length();
        let mut pass = 0;
        while pass < 4 {
            let mut id = 0;
            while id < count {
                let mut g = self.global(id)?;
                let derived = g.def == LINKER && (g.at == ALIAS || g.at == DIFF);
                if derived != (pass > 0) {
                    id += 1;
                    continue;
                }
                g.address = match g.def {
                    IN_SECTION => {
                        if g.object == NONE {
                            if g.section != NONE && (g.section as u64) < self.parts.length() {
                                self.part_address(g.section)?.wrapping_add(g.value)
                            } else {
                                0
                            }
                        } else {
                            let o = self.object(g.object)?;
                            if g.section < o.section_count {
                                let part = o.parts as u32 + g.section;
                                let base = self.part_address(part)?;
                                let shift = self.shift(part, g.value)?;
                                base.wrapping_add(g.value).wrapping_sub(shift)
                            } else {
                                0
                            }
                        }
                    }
                    ABSOLUTE => g.value,
                    COMMON => {
                        if self.options.image == Image::Relocatable {
                            g.value
                        } else {
                            self.part_address(g.section)?.wrapping_add(g.value)
                        }
                    }
                    LINKER => {
                        if g.at == ALIAS {
                            let t = self.global(g.section)?;
                            g.kind = t.kind;
                            t.address.wrapping_add(g.value)
                        } else if g.at == DIFF {
                            let a = self.global(g.section)?;
                            let b = self.global(g.value as u32)?;
                            a.address.wrapping_sub(b.address)
                        } else {
                            let mut name = [0u8; NAME];
                            let n = self.symbols.name(&mut self.system, id, &mut name);
                            self.linker_value(&name[..n], g.at)?
                        }
                    }
                    _ => 0,
                };
                self.set_global(id, &g)?;
                id += 1;
            }
            pass += 1;
        }
        let n = self.options.entry_length;
        let mut entry = [0u8; NAME];
        entry[..n].copy_from_slice(&self.options.entry[..n]);
        let found = self.symbols.find(&mut self.system, &entry[..n]);
        let defined = match found {
            Some(id) => {
                let g = self.global(id)?;
                if g.defined() {
                    self.layout.entry = g.address;
                    true
                } else {
                    false
                }
            }
            None => false,
        };
        if !defined && self.options.image != Image::Relocatable {
            if self.options.entry_given && self.options.image != Image::Shared {
                return Err(self.error(
                    b"K001",
                    &[b"`", &entry[..n], b"`, the entry point (--entry)"],
                ));
            }
            if self.options.image == Image::Executable || self.options.image == Image::Pie {
                return Err(self.error(
                    b"K006",
                    &[
                        b"`",
                        &entry[..n],
                        b"` is not defined; link start-up code that defines it, or give --entry",
                    ],
                ));
            }
            self.layout.entry = match self.section_names.find(&mut self.system, b".text") {
                Ok(Some(t)) => self.section(t.index)?.address,
                _ => 0,
            };
        }
        Ok(())
    }

    fn linker_value(&mut self, name: &[u8], at: u32) -> Result<u64, Stop> {
        match at {
            START | END => match self.provided_section(name) {
                Some(id) => {
                    let s = self.section(id)?;
                    Ok(if at == START {
                        s.address
                    } else {
                        s.address + s.size
                    })
                }
                None => self.edge(DATA_END),
            },
            GP => {
                let sdata = match self.section_names.find(&mut self.system, b".sdata") {
                    Ok(Some(n)) => Some(self.section(n.index)?.address),
                    _ => None,
                };
                let start = match sdata {
                    Some(a) => a,
                    None => match self.first_with(Flags::WRITE)? {
                        Some(s) => s.address,
                        None => self.edge(ALL_END)?,
                    },
                };
                Ok(start + 0x800)
            }
            ZERO => Ok(0),
            TLS_START => Ok(self.layout.tls_start),
            _ => self.edge(at),
        }
    }

    fn edge(&mut self, at: u32) -> Result<u64, Stop> {
        let count = self.layout.order.length();
        let mut data_end = 0u64;
        let mut all_end = 0u64;
        let mut bss = None;
        let mut k = 0;
        while k < count {
            let id = self.get_order(k)?;
            k += 1;
            let s = self.section(id)?;
            if !s.alloc() || (s.nobits() && s.flags & Flags::TLS != 0) {
                continue;
            }
            let end = s.address + s.size;
            if end > all_end {
                all_end = end;
            }
            if !s.nobits() && end > data_end {
                data_end = end;
            }
            if s.nobits() && bss.is_none() {
                bss = Some(s.address);
            }
        }
        Ok(match at {
            DATA_END => data_end,
            ALL_END => all_end,
            _ => match bss {
                Some(b) => b,
                None => data_end,
            },
        })
    }

    pub fn tables(&mut self) -> Result<(), Stop> {
        let image = self.options.image;
        let bits = self.bits;
        if self.has_dynamic() {
            let mut count = 1u32;
            let mut id = 0;
            while id < self.symbols.length() {
                let mut g = self.global(id)?;
                let export = image == Image::Shared
                    && g.defined()
                    && !self.removed(&g)?
                    && !g.hidden()
                    && g.def != LINKER
                    && (g.binding == 1 || g.binding == 2);
                if export || g.flags & crate::symbols::DYNAMIC != 0 {
                    let mut name = [0u8; NAME];
                    let n = self.symbols.name(&mut self.system, id, &mut name);
                    g.dynstr_at = match self.layout.dynstr_table.add(&mut self.system, &name[..n]) {
                        Ok(at) => at,
                        Err(e) => return Err(self.failed(e, b".dynstr")),
                    };
                    g.flags |= crate::symbols::DYNAMIC;
                    g.dynsym = count;
                    count += 1;
                    self.set_global(id, &g)?;
                }
                id += 1;
            }
            let mut ni = 0;
            while ni < self.layout.needed_count {
                let mut name = [0u8; 128];
                let len = self.layout.needed_lengths[ni] as usize;
                name[..len].copy_from_slice(&self.layout.needed_names[ni][..len]);
                let at = match self.layout.dynstr_table.add(&mut self.system, &name[..len]) {
                    Ok(at) => at,
                    Err(e) => return Err(self.failed(e, b".dynstr")),
                };
                self.layout.needed[ni] = at;
                ni += 1;
            }
            self.layout.dynsym_count = count;
            self.layout.buckets = if count < 8 { 1 } else { count / 2 };
            let mut s = self.section(self.layout.dynsym)?;
            s.size = count as u64 * Symbol::size(bits) as u64;
            self.set_section(self.layout.dynsym, &s)?;
            let mut s = self.section(self.layout.dynstr)?;
            s.size = self.layout.dynstr_table.length();
            self.set_section(self.layout.dynstr, &s)?;
            let mut s = self.section(self.layout.hash)?;
            s.size = 4 * (2 + self.layout.buckets as u64 + count as u64);
            self.set_section(self.layout.hash, &s)?;
            let mut entries = self.layout.needed_count as u32 + 8 + 2 + 1;
            if self.layout.plt != NONE {
                entries += 4;
            }
            if let Ok(Some(ia)) = self.section_names.find(&mut self.system, b".init_array")
                && self.section(ia.index)?.size > 0
            {
                entries += 2;
            }
            if let Ok(Some(fa)) = self.section_names.find(&mut self.system, b".fini_array")
                && self.section(fa.index)?.size > 0
            {
                entries += 2;
            }
            if image == Image::Shared {
                entries += 1;
            }
            self.layout.dynamic_entries = entries;
            let mut s = self.section(self.layout.dynamic)?;
            s.size = entries as u64 * 2 * (bits as u64 / 8);
            self.set_section(self.layout.dynamic, &s)?;
        }
        Ok(())
    }

    pub fn number_symbols(&mut self) -> Result<(), Stop> {
        if !self.options.symbols && self.options.image != Image::Relocatable {
            return Ok(());
        }
        let mut next = 1u32;
        if self.options.image == Image::Relocatable {
            let count = self.layout.order.length();
            let mut k = 0;
            while k < count {
                let id = self.get_order(k)?;
                let mut s = self.section(id)?;
                s.symbol = next;
                next += 1;
                self.set_section(id, &s)?;
                k += 1;
            }
        }
        let objects = self.objects.length() as u32;
        let mut index = 0;
        while index < objects {
            let mut o = self.object(index)?;
            index += 1;
            o.out_first = next;
            if o.symtab != 0 {
                let reader = self.reader(&o)?;
                let table = self.elf_section(&o, &reader, o.symtab)?;
                let strings = self.elf_section(&o, &reader, o.strtab)?;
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
                        if s.binding != Binding::Local {
                            continue;
                        }
                        let mut name = [0u8; NAME];
                        let l = self.elf_name(&o, &reader, &strings, s.name, &mut name)?;
                        if !self.kept_local(&o, &s, &name[..l])? {
                            continue;
                        }
                        let at = match self.layout.strtab.add(&mut self.system, &name[..l]) {
                            Ok(at) => at,
                            Err(e) => return Err(self.failed(e, b".strtab")),
                        };
                        self.set_mapped(&o, i, NONE, next, at)?;
                        next += 1;
                    }
                    first += n as u64;
                }
            }
            o.out_count = next - o.out_first;
            self.set_object(index - 1, &o)?;
        }
        next = self.compartment_locals(next)?;
        self.layout.symtab_locals = next;
        let mut id = 0;
        while id < self.symbols.length() {
            let mut g = self.global(id)?;
            if (g.defined() || g.refs != 0) && !self.removed(&g)? && !self.compartment_local(id)? {
                let mut name = [0u8; NAME];
                let n = self.symbols.name(&mut self.system, id, &mut name);
                g.name_at = match self.layout.strtab.add(&mut self.system, &name[..n]) {
                    Ok(at) => at,
                    Err(e) => return Err(self.failed(e, b".strtab")),
                };
                g.symtab = next;
                next += 1;
                self.set_global(id, &g)?;
            }
            id += 1;
        }
        self.layout.symtab_count = next;
        Ok(())
    }

    fn removed(&mut self, g: &crate::symbols::Global) -> Result<bool, Stop> {
        if g.def != IN_SECTION || g.object == NONE {
            return Ok(false);
        }
        let o = self.object(g.object)?;
        if g.section >= o.section_count {
            return Ok(false);
        }
        let p = self.part(o.parts as u32 + g.section)?;
        Ok(p.output == NONE)
    }

    fn kept_local(
        &mut self,
        o: &crate::object::Object,
        s: &Symbol,
        name: &[u8],
    ) -> Result<bool, Stop> {
        if s.kind == Symbol::SECTION || s.kind == Symbol::FILE {
            return Ok(false);
        }
        if s.section == Symbol::ABSOLUTE {
            return Ok(true);
        }
        if s.section == Symbol::UNDEFINED
            && crate::cheriot::vendor_symbol(name)
            && self.options.image == Image::Relocatable
        {
            return Ok(true);
        }
        if s.section == Symbol::UNDEFINED || s.section >= o.section_count {
            return Ok(false);
        }
        let p = self.part(o.parts as u32 + s.section)?;
        Ok(p.output != NONE)
    }

    pub fn number_sections(&mut self) -> Result<(), Stop> {
        let image = self.options.image;
        if image == Image::Raw {
            return Ok(());
        }
        let count = self.layout.order.length();
        let mut index = 1;
        let mut k = 0;
        while k < count {
            let id = self.get_order(k)?;
            k += 1;
            let mut s = self.section(id)?;
            let mut name = [0u8; NAME];
            let n = self.section_name(id, &mut name);
            s.name = match self.layout.shstrtab.add(&mut self.system, &name[..n]) {
                Ok(at) => at,
                Err(e) => return Err(self.failed(e, b".shstrtab")),
            };
            s.index = index;
            index += 1;
            self.set_section(id, &s)?;
        }
        if image == Image::Relocatable {
            k = 0;
            while k < count {
                let id = self.get_order(k)?;
                k += 1;
                let mut s = self.section(id)?;
                s.relocations = self.count_relocations(&s)?;
                if s.relocations > 0 {
                    let mut name = [0u8; NAME];
                    let n0 = append(&mut name, 0, b".rela");
                    let n = self.section_name(id, &mut name[n0..]);
                    let at = match self.layout.shstrtab.add(&mut self.system, &name[..n0 + n]) {
                        Ok(at) => at,
                        Err(e) => return Err(self.failed(e, b".shstrtab")),
                    };
                    s.rela = index;
                    s.rela_name = at;
                    index += 1;
                }
                self.set_section(id, &s)?;
            }
        }
        let symbols = self.options.symbols || image == Image::Relocatable;
        if symbols {
            self.layout.symtab_index = index;
            self.layout.strtab_index = index + 1;
            index += 2;
        }
        self.layout.shstrtab_index = index;
        index += 1;
        self.layout.section_count = index;
        Ok(())
    }

    fn count_relocations(&mut self, s: &Section) -> Result<u64, Stop> {
        let mut total = 0u64;
        let mut p = s.first;
        while p != NONE {
            let part = self.part(p)?;
            total += part.relocations as u64;
            p = part.next;
        }
        Ok(total)
    }

    pub fn table_names(&mut self) -> Result<[u32; 3], Stop> {
        let mut out = [0u32; 3];
        let names: [&[u8]; 3] = [b".symtab", b".strtab", b".shstrtab"];
        let mut i = 0;
        while i < 3 {
            out[i] = match self.layout.shstrtab.add(&mut self.system, names[i]) {
                Ok(at) => at,
                Err(e) => return Err(self.failed(e, b".shstrtab")),
            };
            i += 1;
        }
        Ok(out)
    }

    fn count_eh_fdes(&mut self, eh_id: u32) -> Result<u32, Stop> {
        let s = self.section(eh_id)?;
        let mut count = 0u32;
        let mut index = s.first;
        while index != NONE {
            let p = self.part(index)?;
            index = p.next;
            if p.object == NONE || p.size < 8 {
                continue;
            }
            let o = self.object(p.object)?;
            let reader = self.reader(&o)?;
            let mut pos = 0u64;
            while pos + 8 <= p.size {
                let mut hdr = [0u8; 8];
                self.elf_bytes(&o, &reader, p.offset + pos, &mut hdr)?;
                let len = Field::get32(&hdr, 0) as u64;
                if len == 0 || pos + 4 + len > p.size {
                    break;
                }
                let cie_ptr = Field::get32(&hdr, 4);
                if cie_ptr != 0 {
                    count += 1;
                }
                pos += 4 + len;
            }
        }
        Ok(count)
    }

    pub fn section_type(s: &Section) -> SectionType {
        SectionType::from_number(s.kind)
    }
}

fn after(a: &[u8], pa: u32, b: &[u8], pb: u32) -> bool {
    let mut i = 0;
    while i < a.len() && i < b.len() {
        if a[i] != b[i] {
            return a[i] > b[i];
        }
        i += 1;
    }
    if a.len() != b.len() {
        return a.len() > b.len();
    }
    pa > pb
}
