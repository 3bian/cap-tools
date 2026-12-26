// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Cross-object `SHF_MERGE | SHF_STRINGS` and aligned `.rodata` constant
//! deduplication plus caller/callee locality-aware `.text` ordering (`LD-011`).

use cap_common::text::bytes::Bytes;
use cap_common::text::number::align_up;
use cap_common::window::hash_index::{DEFAULT_INDEX_PAGES, HashIndex, hash_bytes};
use cap_common::window::store::Store;
use cap_common_elf::field::Field;
use cap_common_elf::flags::Flags;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::relocation_type::{Number, RelocationType};

use crate::image::Image;
use crate::linker::{Linker, NONE, Stop};
use crate::part::DISCARDED;
use crate::section::INPUTS;

const MAX_MERGE_PIECE: usize = 512;
const MAP_REC: usize = 24;

pub struct Merged {
    pub bytes: Bytes,
    pub index: HashIndex,
    /// Mapping records: `(part: u32, orig_off: u64, new_off: u64, new_part: u32)` -> 24 bytes
    pub map: Store,
    pub active: bool,
}

impl Merged {
    pub fn new(
        system: &mut cap_common::system::system::System,
        directory: &[u8],
        pages: u32,
    ) -> Option<Merged> {
        let bytes = Bytes::new(system, directory, pages).ok()?;
        let index = HashIndex::new(system, directory, DEFAULT_INDEX_PAGES).ok()?;
        let map = Store::new(system, directory, MAP_REC, pages).ok()?;
        Some(Merged {
            bytes,
            index,
            map,
            active: false,
        })
    }

    pub fn finish(&mut self, system: &mut cap_common::system::system::System) {
        self.bytes.finish(system);
        self.index.finish(system);
        self.map.finish(system);
    }

    pub fn lookup_offset(
        &mut self,
        system: &mut cap_common::system::system::System,
        part: u32,
        orig_off: u64,
    ) -> Option<(u32, u64)> {
        if !self.active {
            return None;
        }
        let mut i = 0u64;
        let n = self.map.length();
        let mut rec = [0u8; MAP_REC];
        while i < n {
            if self.map.get(system, i, &mut rec).is_err() {
                return None;
            }
            let p = Field::get(&rec, 0, 4) as u32;
            let o = Field::get(&rec, 4, 8);
            if p == part && o == orig_off {
                let new_off = Field::get(&rec, 12, 8);
                let new_part = Field::get(&rec, 20, 4) as u32;
                return Some((new_part, new_off));
            }
            i += 1;
        }
        None
    }

    fn record_map(
        &mut self,
        system: &mut cap_common::system::system::System,
        part: u32,
        orig_off: u64,
        new_part: u32,
        new_off: u64,
    ) -> bool {
        let mut rec = [0u8; MAP_REC];
        Field::set(&mut rec, 0, 4, part as u64);
        Field::set(&mut rec, 4, 8, orig_off);
        Field::set(&mut rec, 12, 8, new_off);
        Field::set(&mut rec, 20, 4, new_part as u64);
        self.map.add(system, &rec).is_ok()
    }
}

pub const MERGED_RODATA: u8 = 64;

impl Linker {
    /// Deduplicate cross-object `SHF_MERGE | SHF_STRINGS` and aligned constant
    /// `SHF_MERGE` sections while preserving capability alignment (`LD-011`).
    pub fn merge_rodata(&mut self) -> Result<(), Stop> {
        if self.options.image == Image::Relocatable || !self.options.relax {
            return Ok(());
        }
        let count = self.parts.length() as u32;
        let mut merge_candidates = 0u32;
        let mut max_align = 1u64;
        let mut i = 0u32;
        while i < count {
            let p = self.part(i)?;
            if !p.special()
                && p.live()
                && p.output != NONE
                && p.object != NONE
                && p.rela == 0
                && p.size > 0
                && p.flags & Flags::ALLOC != 0
                && p.flags & Flags::WRITE == 0
                && p.flags & Flags::EXECUTE == 0
                && p.flags & Flags::MERGE != 0
            {
                merge_candidates += 1;
                if p.align > max_align {
                    max_align = p.align;
                }
            }
            i += 1;
        }
        if merge_candidates < 2 {
            return Ok(());
        }

        // Create a single synthetic merged part in `.rodata` preserving max capability alignment.
        let mut mp = crate::part::Part::new(NONE);
        mp.kind = cap_common_elf::section_type::SectionType::Progbits.number();
        mp.flags = Flags::ALLOC | Flags::MERGE;
        mp.align = max_align;
        mp.state = crate::part::LIVE;
        mp.synthetic = MERGED_RODATA;
        let merged_part_idx = self.add_part(&mp)?;

        let mut merged_len = 0u64;
        let mut any_merged = false;

        i = 0;
        while i < count {
            let p = self.part(i)?;
            if p.special()
                || !p.live()
                || p.output == NONE
                || p.object == NONE
                || p.rela != 0
                || p.size == 0
                || p.flags & Flags::ALLOC == 0
                || p.flags & Flags::WRITE != 0
                || p.flags & Flags::EXECUTE != 0
                || p.flags & Flags::MERGE == 0
            {
                i += 1;
                continue;
            }
            let is_strings = p.flags & Flags::STRINGS != 0;
            let o = self.object(p.object)?;
            let reader = self.reader(&o)?;
            let sec = self.elf_section(&o, &reader, (i as u64 - o.parts) as u32)?;
            let entsize = if sec.entry_size > 0 {
                sec.entry_size
            } else if is_strings {
                1
            } else {
                p.size
            };
            let align = if p.align == 0 { 1 } else { p.align };
            if !is_strings && (entsize == 0 || entsize > MAX_MERGE_PIECE as u64 || p.size % entsize != 0)
            {
                i += 1;
                continue;
            }

            let mut piece = [0u8; MAX_MERGE_PIECE];
            let mut off = 0u64;
            let mut ok_part = true;
            while off < p.size {
                let len = if is_strings {
                    let mut slen = 0usize;
                    while off + slen as u64 <= p.size && slen < MAX_MERGE_PIECE {
                        if off + slen as u64 == p.size {
                            break;
                        }
                        let mut b = [0u8; 1];
                        self.elf_bytes(&o, &reader, p.offset + off + slen as u64, &mut b)?;
                        piece[slen] = b[0];
                        slen += 1;
                        if b[0] == 0 {
                            break;
                        }
                    }
                    if slen == 0 || piece[slen - 1] != 0 {
                        ok_part = false;
                        break;
                    }
                    slen
                } else {
                    let elen = entsize as usize;
                    self.elf_bytes(&o, &reader, p.offset + off, &mut piece[..elen])?;
                    elen
                };

                let h = hash_bytes(&piece[..len]);
                let mut found_off: Option<u64> = None;
                let mut probe = self.merged.index.probe(h);
                loop {
                    let next_entry = match self.merged.index.probe_next(&mut self.system, h, &mut probe) {
                        Ok(v) => v,
                        Err(_) => return Err(self.window()),
                    };
                    let (stored_len, stored_off) = match next_entry {
                        Some(pair) => pair,
                        None => break,
                    };
                    if stored_len == len as u64 && stored_off % align == 0 {
                        let mut existing = [0u8; MAX_MERGE_PIECE];
                        let got = match self
                            .merged
                            .bytes
                            .copy(&mut self.system, stored_off, &mut existing[..len])
                        {
                            Ok(n) => n,
                            Err(_) => return Err(self.window()),
                        };
                        if got == len && existing[..len] == piece[..len] {
                            found_off = Some(stored_off);
                            break;
                        }
                    }
                }
                let target_off = match found_off {
                    Some(existing_off) => existing_off,
                    None => {
                        let aligned = align_up(merged_len, align);
                        let zeros = [0u8; 64];
                        let mut pad = aligned - merged_len;
                        while pad > 0 {
                            let step = if pad > 64 { 64 } else { pad as usize };
                            if self
                                .merged
                                .bytes
                                .add(&mut self.system, &zeros[..step])
                                .is_err()
                            {
                                return Err(self.window());
                            }
                            pad -= step as u64;
                        }
                        if self
                            .merged
                            .bytes
                            .add(&mut self.system, &piece[..len])
                            .is_err()
                        {
                            return Err(self.window());
                        }
                        merged_len = aligned + len as u64;
                        if self
                            .merged
                            .index
                            .insert(&mut self.system, h, len as u64, aligned)
                            .is_err()
                        {
                            return Err(self.window());
                        }
                        aligned
                    }
                };
                if !self
                    .merged
                    .record_map(&mut self.system, i, off, merged_part_idx, target_off)
                {
                    return Err(self.window());
                }
                off += len as u64;
            }
            if ok_part {
                // Mark original merged input part zero-sized & discarded from its section chain
                let mut old_p = self.part(i)?;
                old_p.state |= DISCARDED;
                self.set_part(i, &old_p)?;
                any_merged = true;
            }
            i += 1;
        }

        if !any_merged {
            return Ok(());
        }

        self.merged.active = true;
        // Remove discarded merged parts from output section chains & recompute sizes
        let sec_count = self.sections.length() as u32;
        let mut sid = 0u32;
        while sid < sec_count {
            let mut s = self.section(sid)?;
            if s.synthetic == INPUTS && s.first != NONE {
                let mut new_first = NONE;
                let mut new_last = NONE;
                let mut cur = s.first;
                let mut size = 0u64;
                while cur != NONE {
                    let mut p = self.part(cur)?;
                    let nxt = p.next;
                    if p.state & DISCARDED != 0 {
                        p.next = NONE;
                        self.set_part(cur, &p)?;
                    } else {
                        let a = if p.align == 0 { 1 } else { p.align };
                        p.at = align_up(size, a);
                        size = p.at + p.size;
                        p.next = NONE;
                        self.set_part(cur, &p)?;
                        if new_first == NONE {
                            new_first = cur;
                        } else {
                            let mut prev = self.part(new_last)?;
                            prev.next = cur;
                            self.set_part(new_last, &prev)?;
                        }
                        new_last = cur;
                    }
                    cur = nxt;
                }
                s.first = new_first;
                s.last = new_last;
                s.size = size;
                self.set_section(sid, &s)?;
            }
            sid += 1;
        }

        // Attach synthetic merged rodata part into `.rodata`
        let mut final_mp = self.part(merged_part_idx)?;
        final_mp.size = merged_len;
        self.set_part(merged_part_idx, &final_mp)?;
        let make = crate::section::Section::new(
            cap_common_elf::section_type::SectionType::Progbits.number(),
            Flags::ALLOC,
            max_align,
            INPUTS,
        );
        let ro_id = self.output_section(b".rodata", &make)?;
        self.add_to_section(ro_id, merged_part_idx)?;

        // Update any global symbols defined inside merged input parts
        let mut gid = 0u32;
        while gid < self.symbols.length() {
            let mut g = self.global(gid)?;
            if g.def == crate::symbols::IN_SECTION && g.object != NONE {
                let o = self.object(g.object)?;
                if g.section < o.section_count {
                    let orig_part = o.parts as u32 + g.section;
                    if let Some((new_part, new_off)) =
                        self.merged
                            .lookup_offset(&mut self.system, orig_part, g.value)
                    {
                        g.object = NONE;
                        g.section = new_part;
                        g.value = new_off;
                        self.set_global(gid, &g)?;
                    }
                }
            }
            gid += 1;
        }
        Ok(())
    }

    /// Reorder `.text` input parts in caller/callee BFS locality order so short
    /// branches and CHERIoT `<= 64 KiB` exports stay in range (`LD-011`).
    pub fn locality_order_text(&mut self) -> Result<(), Stop> {
        if self.options.image == Image::Relocatable
            || self.options.firmware_length > 0
            || !self.options.relax
        {
            return Ok(());
        }
        let text_id = match self.section_names.find(&mut self.system, b".text") {
            Ok(Some(n)) => n.index,
            _ => return Ok(()),
        };
        let s = self.section(text_id)?;
        if s.synthetic != INPUTS || s.first == NONE {
            return Ok(());
        }
        const MAX_PARTS: usize = 256;
        let mut parts = [NONE; MAX_PARTS];
        let mut count = 0usize;
        let mut cur = s.first;
        while cur != NONE {
            if count >= MAX_PARTS {
                return Ok(());
            }
            parts[count] = cur;
            count += 1;
            cur = self.part(cur)?.next;
        }
        if count <= 2 {
            return Ok(());
        }

        let mut visited = [false; MAX_PARTS];
        let mut ordered = [NONE; MAX_PARTS];
        let mut ord_len = 0usize;
        let mut queue = [0usize; MAX_PARTS];
        let mut qhead = 0usize;
        let mut qtail = 0usize;

        // Seed BFS with the entry symbol's part if inside `.text`
        let mut entry = [0u8; crate::linker::NAME];
        let en = self.options.entry_length;
        entry[..en].copy_from_slice(&self.options.entry[..en]);
        if let Some(eid) = self.symbols.find(&mut self.system, &entry[..en]) {
            let g = self.global(eid)?;
            if g.def == crate::symbols::IN_SECTION && g.object != NONE {
                let o = self.object(g.object)?;
                if g.section < o.section_count {
                    let epart = o.parts as u32 + g.section;
                    let mut idx = 0;
                    while idx < count {
                        if parts[idx] == epart {
                            visited[idx] = true;
                            queue[qtail] = idx;
                            qtail += 1;
                            break;
                        }
                        idx += 1;
                    }
                }
            }
        }
        if qtail == 0 {
            visited[0] = true;
            queue[0] = 0;
            qtail = 1;
        }

        // BFS along direct call/jump relocation edges to keep callers next to callees
        let mut seed_cursor = 0usize;
        loop {
            while qhead < qtail {
                let u = queue[qhead];
                qhead += 1;
                let p_idx = parts[u];
                ordered[ord_len] = p_idx;
                ord_len += 1;

                let p = self.part(p_idx)?;
                if p.object == NONE || p.rela == 0 {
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
                        let num = r.kind.number();
                        if num != Number::CALL && num != Number::CALL_PLT && num != Number::JAL {
                            continue;
                        }
                        let target = self.target(&o, &reader, r.symbol)?;
                        let target_part = if target.global != NONE {
                            let g = self.global(target.global)?;
                            if g.def == crate::symbols::IN_SECTION {
                                if g.object == NONE {
                                    g.section
                                } else {
                                    let to = self.object(g.object)?;
                                    if g.section < to.section_count {
                                        to.parts as u32 + g.section
                                    } else {
                                        NONE
                                    }
                                }
                            } else {
                                NONE
                            }
                        } else if target.symbol.section != 0
                            && target.symbol.section < o.section_count
                        {
                            o.parts as u32 + target.symbol.section
                        } else {
                            NONE
                        };
                        if target_part != NONE {
                            let mut vi = 0;
                            while vi < count {
                                if !visited[vi] && parts[vi] == target_part {
                                    visited[vi] = true;
                                    queue[qtail] = vi;
                                    qtail += 1;
                                    break;
                                }
                                vi += 1;
                            }
                        }
                    }
                    first += n as u64;
                }
            }
            // Pick next unvisited part in original order
            while seed_cursor < count && visited[seed_cursor] {
                seed_cursor += 1;
            }
            if seed_cursor >= count {
                break;
            }
            visited[seed_cursor] = true;
            queue[qtail] = seed_cursor;
            qtail += 1;
        }

        // Re-link `.text` parts in locality order and recompute offsets
        let mut size = 0u64;
        let mut j = 0;
        while j < ord_len {
            let idx = ordered[j];
            let mut p = self.part(idx)?;
            let a = if p.align == 0 { 1 } else { p.align };
            p.at = align_up(size, a);
            size = p.at + p.size;
            p.next = if j + 1 < ord_len {
                ordered[j + 1]
            } else {
                NONE
            };
            self.set_part(idx, &p)?;
            j += 1;
        }
        let mut sec = self.section(text_id)?;
        sec.first = ordered[0];
        sec.last = ordered[ord_len - 1];
        sec.size = size;
        self.set_section(text_id, &sec)?;
        Ok(())
    }
}
