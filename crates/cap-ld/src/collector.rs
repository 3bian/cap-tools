// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::window::store::Store;
use cap_common_elf::binding::Binding;
use cap_common_elf::field::Field;
use cap_common_elf::flags::Flags;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::relocation_type::RelocationType;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::symbol::Symbol;

use crate::image::Image;
use crate::linker::{Linker, NAME, NONE, Stop};
use crate::object::Object;
use crate::options::KEEP;
use crate::part::{LIVE, Part};
use crate::symbols::IN_SECTION;

pub struct Collector {
    pending: Store,
}

impl Collector {
    pub fn new(linker: &mut Linker) -> Result<Collector, Stop> {
        let dir = linker.dir();
        match Store::new(
            &mut linker.system,
            &dir[..linker.directory_length],
            4,
            linker.pages,
        ) {
            Ok(pending) => Ok(Collector { pending }),
            Err(_) => Err(linker.window()),
        }
    }

    fn push(&mut self, linker: &mut Linker, index: u32) -> Result<(), Stop> {
        let mut p = linker.part(index)?;
        if p.live() || p.special() {
            return Ok(());
        }
        p.state |= LIVE;
        linker.set_part(index, &p)?;
        let mut b = [0u8; 4];
        Field::set(&mut b, 0, 4, index as u64);
        if self.pending.add(&mut linker.system, &b).is_err() {
            return Err(linker.window());
        }
        Ok(())
    }

    fn global(&mut self, linker: &mut Linker, id: u32) -> Result<(), Stop> {
        let g = match linker.symbols.get(&mut linker.system, id) {
            Some(g) => g,
            None => return Err(linker.window()),
        };
        if g.def == IN_SECTION && g.object != NONE {
            let o = linker.object(g.object)?;
            if g.section < o.section_count {
                self.push(linker, o.parts as u32 + g.section)?;
            }
        }
        Ok(())
    }

    pub fn mark(&mut self, linker: &mut Linker) -> Result<(), Stop> {
        let mut entry = [0u8; NAME];
        let n = linker.options.entry_length;
        entry[..n].copy_from_slice(&linker.options.entry[..n]);
        if let Some(id) = linker.symbols.find(&mut linker.system, &entry[..n]) {
            self.global(linker, id)?;
        }
        let mut e = 0;
        while e < linker.options.list.length() {
            let entry = match linker.options.get(&mut linker.system, e) {
                Some(x) => x,
                None => return Err(linker.window()),
            };
            if entry.kind == crate::options::DEFINE && !entry.numeric {
                let mut other = [0u8; NAME];
                let l = linker.options.copy(
                    &mut linker.system,
                    entry.text,
                    entry.text_length,
                    &mut other,
                );
                if let Some(id) = linker.symbols.find(&mut linker.system, &other[..l]) {
                    self.global(linker, id)?;
                }
            }
            e += 1;
        }
        let every_global =
            linker.options.image == Image::Shared || linker.options.image == Image::Relocatable;
        if every_global {
            let mut id = 0;
            while id < linker.symbols.length() {
                let g = match linker.symbols.get(&mut linker.system, id) {
                    Some(g) => g,
                    None => return Err(linker.window()),
                };
                let keep = if linker.options.compartment {
                    !linker.compartment_local(id)?
                } else {
                    !g.hidden() || linker.options.image == Image::Relocatable
                };
                if keep {
                    self.global(linker, id)?;
                }
                id += 1;
            }
        }
        let count = linker.parts.length() as u32;
        let mut index = 0;
        while index < count {
            let p = linker.part(index)?;
            if !p.special() && self.root(linker, &p)? {
                if p.flags & Flags::ALLOC == 0 {
                    let mut live = p;
                    live.state |= LIVE;
                    linker.set_part(index, &live)?;
                } else {
                    self.push(linker, index)?;
                }
            }
            index += 1;
        }
        self.follow(linker)
    }

    fn root(&mut self, linker: &mut Linker, p: &Part) -> Result<bool, Stop> {
        if p.flags & Flags::ALLOC == 0 || p.flags & Flags::RETAIN != 0 || p.object == NONE {
            return Ok(true);
        }
        if p.kind == SectionType::Note.number()
            || p.kind == SectionType::InitArray.number()
            || p.kind == SectionType::FiniArray.number()
            || p.kind == SectionType::PreinitArray.number()
        {
            return Ok(true);
        }
        let o = linker.object(p.object)?;
        let reader = linker.reader(&o)?;
        let names = linker.elf_section(&o, &reader, o.names)?;
        let mut name = [0u8; NAME];
        let n = linker.elf_name(&o, &reader, &names, p.name, &mut name)?;
        if linker.options.compartment && is_compartment_gc_root(&name[..n]) {
            return Ok(true);
        }
        let mut group = [0u8; NAME];
        let g = match linker.grouped_by_flag(&name[..n], &mut group)? {
            Some(l) => l,
            None => crate::placement::group(&name[..n], linker.options.image, &mut group),
        };
        let mut e = 0;
        while e < linker.options.list.length() {
            let entry = match linker.options.get(&mut linker.system, e) {
                Some(x) => x,
                None => return Err(linker.window()),
            };
            if entry.kind == KEEP {
                let mut keep = [0u8; NAME];
                let l = linker.options.copy(
                    &mut linker.system,
                    entry.name,
                    entry.name_length,
                    &mut keep,
                );
                if crate::options::matches(&keep[..l], &name[..n])
                    || crate::options::matches(&keep[..l], &group[..g])
                {
                    return Ok(true);
                }
            }
            e += 1;
        }
        Ok(false)
    }

    fn follow(&mut self, linker: &mut Linker) -> Result<(), Stop> {
        while self.pending.length() > 0 {
            let last = self.pending.length() - 1;
            let mut b = [0u8; 4];
            if self.pending.get(&mut linker.system, last, &mut b).is_err() {
                return Err(linker.window());
            }
            self.pending.truncate(last);
            let index = Field::get(&b, 0, 4) as u32;
            let p = linker.part(index)?;
            if p.rela == 0 || p.object == NONE {
                continue;
            }
            let o = linker.object(p.object)?;
            let reader = linker.reader(&o)?;
            let table = linker.elf_section(&o, &reader, p.rela)?;
            let symtab = if o.symtab != 0 {
                Some(linker.elf_section(&o, &reader, o.symtab)?)
            } else {
                None
            };
            let mut batch = [Relocation::new(0, 0, RelocationType::None, 0); 32];
            let mut first = 0u64;
            loop {
                let n = linker.elf_relocations(&o, &reader, &table, first, &mut batch)?;
                if n == 0 {
                    break;
                }
                let mut k = 0;
                while k < n {
                    let r = batch[k];
                    k += 1;
                    if r.symbol == 0 || r.symbol >= o.symbol_count {
                        continue;
                    }
                    let (global, _) = linker.mapped(&o, r.symbol)?;
                    if global != NONE {
                        self.global(linker, global)?;
                        continue;
                    }
                    if let Some(ref t) = symtab {
                        let mut one = [Symbol::new(0, Binding::Local, 0, 0, 0); 1];
                        linker.elf_symbols(&o, &reader, t, r.symbol as u64, &mut one)?;
                        let s = one[0].section;
                        if s != 0 && s < o.section_count {
                            self.push(linker, o.parts as u32 + s)?;
                        }
                    }
                }
                first += n as u64;
            }
        }
        Ok(())
    }

    pub fn finish(&mut self, linker: &mut Linker) {
        self.pending.finish(&mut linker.system);
    }
}

impl Linker {
    pub fn all_live(&mut self) -> Result<(), Stop> {
        let count = self.parts.length() as u32;
        let mut index = 0;
        while index < count {
            let mut p: Part = self.part(index)?;
            if !p.special() {
                p.state |= LIVE;
                self.set_part(index, &p)?;
            }
            index += 1;
        }
        Ok(())
    }

    pub fn gc(&mut self) -> Result<(), Stop> {
        if !self.options.gc {
            return self.all_live();
        }
        let mut c = Collector::new(self)?;
        let result = c.mark(self);
        c.finish(self);
        result
    }
}

pub fn part_of(o: &Object, section: u32) -> u32 {
    o.parts as u32 + section
}

fn is_compartment_gc_root(name: &[u8]) -> bool {
    name.starts_with(b".compartment_exports")
        || name.starts_with(b".compartment_error_handler")
        || name.starts_with(b".compartment_sealing_keys")
        || name.starts_with(b".sealing_key1")
        || name.starts_with(b".sealing_key2")
        || name.starts_with(b".sealing_key3")
        || name.starts_with(b".cheriot_initialiser")
        || name.starts_with(b".sealed_objects")
        || name.starts_with(b".cheriot_compartment_header")
        || name.starts_with(b".cheriot_export_table")
        || name.starts_with(b".loader_start")
        || name.starts_with(b".loader_trusted_stack")
        || name.starts_with(b".loader_stack")
        || name.starts_with(b".trusted_stack")
        || name.starts_with(b".stack")
        || name.starts_with(b".init_array")
}
