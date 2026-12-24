// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::number::{decimal, hex};
use cap_common::window::store::Store;
use cap_common_elf::field::Field;
use cap_common_elf::flags::Flags;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::relocation_type::{Number, RelocationType};
use cap_common_elf::symbol::Symbol;
use cap_common_riscv::capability::Format;

use crate::linker::{Linker, NONE, Stop};
use crate::object::Object;
use crate::part::Part;
use crate::slots::{ADDRESS, Slots, Target};

pub const ENTRY: usize = 40;

pub const VENDOR_SYMBOL: &[u8] = b"CAP";

pub struct Entries {
    pub table: Store,
}

impl Entries {
    pub fn new(linker: &mut Linker) -> Result<Entries, Stop> {
        let dir = linker.dir();
        let d = &dir[..linker.directory_length];
        match Store::new(&mut linker.system, d, ENTRY, linker.pages) {
            Ok(table) => Ok(Entries { table }),
            Err(_) => Err(linker.window()),
        }
    }

    pub fn finish(&mut self, linker: &mut Linker) {
        self.table.finish(&mut linker.system);
    }

    pub fn get(&mut self, linker: &mut Linker, i: u64) -> Result<[u64; 5], Stop> {
        let mut b = [0u8; ENTRY];
        if self.table.get(&mut linker.system, i, &mut b).is_err() {
            return Err(linker.window());
        }
        Ok([
            Field::get(&b, 0, 8),
            Field::get(&b, 8, 8),
            Field::get(&b, 16, 8),
            Field::get(&b, 24, 8),
            Field::get(&b, 32, 8),
        ])
    }

    fn add(&mut self, linker: &mut Linker, fields: &[u64; 5]) -> Result<(), Stop> {
        let mut b = [0u8; ENTRY];
        let mut k = 0;
        while k < 5 {
            Field::set(&mut b, k * 8, 8, fields[k]);
            k += 1;
        }
        if self.table.add(&mut linker.system, &b).is_err() {
            return Err(linker.window());
        }
        Ok(())
    }
}

impl Linker {
    pub fn capabilities(&self) -> bool {
        let c = &self.cheri[..self.cheri_length];
        let key = b":checked :hardware";
        let mut i = 0;
        while i + key.len() <= c.len() {
            if &c[i..i + key.len()] == key {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn capability_format(&self) -> Option<Format> {
        if self.cheriot() {
            Some(Format::Cheriot)
        } else if self.capabilities() {
            Some(Format::Y)
        } else {
            None
        }
    }

    fn check_representable(&mut self, base: u64, length: u64) -> Result<(), Stop> {
        let format = match self.capability_format() {
            Some(Format::Cheriot) => Format::Cheriot,
            _ => return Ok(()),
        };
        let mask = format.representable_mask(length);
        if format.representable_length(length) == length && base & !mask == 0 {
            return Ok(());
        }
        let mut at = [0u8; 18];
        let an = hex(base, b"0x", &mut at);
        let mut size = [0u8; 20];
        let sn = decimal(length, &mut size);
        Err(self.error(
            b"K003",
            &[
                b"a capability to ",
                &size[..sn],
                b" bytes at ",
                &at[..an],
                b" cannot have exact bounds; align or pad the symbol",
            ],
        ))
    }

    pub fn capability_table(&mut self, slots: &mut Slots) -> Result<(), Stop> {
        if slots.capabilities == 0 {
            return Ok(());
        }
        let word = self.bits as u64 / 8;
        let got = if self.layout.got != NONE {
            self.section(self.layout.got)?.address
        } else {
            0
        };
        let mut i = 0;
        while i < slots.table.length() {
            let slot = slots.get(self, i as u32)?;
            i += 1;
            if slot.kind != ADDRESS {
                continue;
            }
            let (target, o) = self.slot_target(&slot)?;
            let s = self.slot_symbol(&target, &o)?;
            let entry = self.entry(got + slot.at as u64 * word, &target, &o, s, 0)?;
            slots.entries.add(self, &entry)?;
        }
        let count = self.parts.length() as u32;
        let mut index = 0;
        while index < count {
            let p: Part = self.part(index)?;
            index += 1;
            if p.special() || p.output == NONE || p.object == NONE || p.rela == 0 {
                continue;
            }
            let o = self.object(p.object)?;
            let reader = self.reader(&o)?;
            let table = self.elf_section(&o, &reader, p.rela)?;
            let mut batch = [Relocation::new(0, 0, RelocationType::None, 0); 32];
            let mut first = 0u64;
            let mut vendor: Option<u64> = None;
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
                    let after_vendor = vendor == Some(r.offset);
                    vendor = None;
                    if number == Number::VENDOR {
                        if self.names_vendor(&o, &reader, r.symbol)? {
                            vendor = Some(r.offset);
                        }
                        continue;
                    }
                    if number == Number::CAP_CAPABILITY_READ_ONLY && !after_vendor {
                        let mut name = [0u8; 256];
                        let n = self.object_name(&o, &mut name);
                        return Err(self.error(
                            b"K007",
                            &[
                                &name[..n],
                                b": relocation 250 without the R_RISCV_VENDOR naming CAP just before it at the same offset",
                            ],
                        ));
                    }
                    if number != Number::CHERI_CAPABILITY_Y
                        && number != Number::CAP_CAPABILITY_READ_ONLY
                        && number != Number::CHERI_CAPABILITY
                        && number != Number::CHERI_CAPABILITY_CODE
                    {
                        continue;
                    }
                    let target = self.target(&o, &reader, r.symbol)?;
                    let object = Some(o);
                    let s = self.slot_symbol(&target, &object)?;
                    let place = self.relaxed_place(index - 1, r.offset)?;
                    let mut entry = self.entry(place, &target, &object, s, r.addend as u64)?;
                    let top = self.bits - 1;
                    if number == Number::CAP_CAPABILITY_READ_ONLY && entry[4] >> top == 0 {
                        entry[4] |= 1u64 << (top - 1);
                    }
                    if number == Number::CHERI_CAPABILITY_CODE {
                        entry[4] = 1u64 << top;
                    }
                    slots.entries.add(self, &entry)?;
                }
                first += n as u64;
            }
        }
        Ok(())
    }

    fn names_vendor(
        &mut self,
        o: &Object,
        reader: &cap_common_elf::reader::Reader,
        symbol: u32,
    ) -> Result<bool, Stop> {
        self.symbol_named(o, reader, symbol, VENDOR_SYMBOL)
    }

    pub fn symbol_named(
        &mut self,
        o: &Object,
        reader: &cap_common_elf::reader::Reader,
        symbol: u32,
        want: &[u8],
    ) -> Result<bool, Stop> {
        if symbol == 0 || symbol >= o.symbol_count {
            return Ok(false);
        }
        let table = self.elf_section(o, reader, o.symtab)?;
        let strings = self.elf_section(o, reader, o.strtab)?;
        let blank = Symbol::new(
            0,
            cap_common_elf::binding::Binding::Local,
            0,
            Symbol::ABSOLUTE,
            0,
        );
        let mut one = [blank; 1];
        self.elf_symbols(o, reader, &table, symbol as u64, &mut one)?;
        let mut text = [0u8; 256];
        let n = self.elf_name(o, reader, &strings, one[0].name, &mut text)?;
        Ok(&text[..n.min(256)] == want)
    }

    fn entry(
        &mut self,
        location: u64,
        target: &Target,
        o: &Option<Object>,
        s: u64,
        offset: u64,
    ) -> Result<[u64; 5], Stop> {
        let (size, kind, part) = if target.global != NONE {
            let g = self.global(target.global)?;
            let part = if g.object != NONE {
                let owner = self.object(g.object)?;
                if g.section < owner.section_count {
                    owner.parts as u32 + g.section
                } else {
                    NONE
                }
            } else {
                NONE
            };
            (g.size, g.kind, part)
        } else {
            let sym = target.symbol;
            let part = match o {
                Some(owner)
                    if sym.section != Symbol::ABSOLUTE
                        && sym.section != Symbol::UNDEFINED
                        && sym.section < owner.section_count =>
                {
                    owner.parts as u32 + sym.section
                }
                _ => NONE,
            };
            (sym.size, sym.kind, part)
        };
        let (flags, end) = if part != NONE {
            let p = self.part(part)?;
            if p.output != NONE {
                let out = self.section(p.output)?;
                (out.flags, out.address + out.size)
            } else {
                (0, s)
            }
        } else {
            (0, s)
        };
        let mut size_override: Option<u64> = None;
        if target.global != NONE {
            let mut nbuf = [0u8; 264];
            nbuf[..5].copy_from_slice(b"size$");
            let nl = self
                .symbols
                .name(&mut self.system, target.global, &mut nbuf[5..]);
            if nl > 0
                && nl + 5 <= nbuf.len()
                && let Some(sid) = self.symbols.find(&mut self.system, &nbuf[..5 + nl])
            {
                let sg = self.global(sid)?;
                if sg.def != crate::symbols::UNDEFINED {
                    size_override = Some(sg.address);
                }
            }
        }
        let length = match size_override {
            Some(sz) => sz,
            None if size != 0 => size,
            None => end.saturating_sub(s),
        };
        let top = self.bits - 1;
        let mut permissions = 0u64;
        let is_function = kind == Symbol::FUNCTION || flags & Flags::EXECUTE != 0;
        if is_function {
            permissions |= 1u64 << top;
        } else {
            self.check_representable(s, length)?;
            if part != NONE && flags & Flags::WRITE == 0 {
                permissions |= 1u64 << (top - 1);
            }
        }
        Ok([location, s, offset, length, permissions])
    }
}
