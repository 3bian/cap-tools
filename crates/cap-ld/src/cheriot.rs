// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod encodings;

use cap_common::text::words::copy;
use cap_common_elf::flags::Flags;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::relocation_type::Number;
use cap_common_elf::section_names::family;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::symbol::Symbol;
use cap_common_riscv::encoding::pack;
use cap_common_riscv::encoding::values::fields;
use cap_common_riscv::tables::CHERIOT;
use cap_common_riscv::tables::OPERANDS;
use cap_common_riscv::tables::set::Set;
pub use encodings::Encodings;
use crate::linker::{Linker, NAME, NONE, Stop};
use crate::object::Object;
use crate::part::{COMPARTMENT_HEADER, LIVE, Part, SWITCHER_SLOT};
use crate::relocator::Relocator;
use crate::section::{INPUTS, Section};
use crate::slots::{Slots, Target};
use crate::symbols::{IN_SECTION, LINKER, UNDEFINED};
use crate::table::{Family, Row};

pub const CGP: u64 = 4;
const CHERIOT_TABLE: &[u8] = b"xcheriot";

const GROUPS: [(&[u8], &[u8]); 19] = [
    (b".compartment_exports", b".compartment_export_table"),
    (b".compartment_sealing_keys", b".compartment_sealing_keys"),
    (b".sealing_key1", b".compartment_sealing_keys"),
    (b".sealing_key2", b".compartment_sealing_keys"),
    (b".sealing_key3", b".compartment_sealing_keys"),
    (b".compartment_imports", b".compartment_import_table"),
    (b".compartment_error_handler_stackless", b".text"),
    (b".compartment_error_handler", b".text"),
    (b".compartment_entries", b".text"),
    (b".text", b".text"),
    (b".init_array", b".init_array"),
    (b".rodata", b".rodata"),
    (b".srodata", b".rodata"),
    (b".data.rel.ro", b".rodata"),
    (b".data", b".data"),
    (b".sdata", b".data"),
    (b".sbss", b".bss"),
    (b".bss", b".bss"),
    (b".sealed_objects", b".sealed_objects"),
];

pub const HANDLERS: [(&[u8], usize); 2] = [
    (b"compartment_error_handler", 16),
    (b"compartment_error_handler_stackless", 18),
];

pub const HEADER_SIZE: usize = 20;
pub const INITIALISER: &[u8] = b".cheriot_initialiser";
pub const NO_HANDLER: u16 = 0xffff;

pub const SECTIONS: [&[u8]; 9] = [
    b".compartment_export_table",
    b".compartment_sealing_keys",
    b".compartment_import_table",
    b".text",
    b".init_array",
    b".rodata",
    b".data",
    b".bss",
    b".sealed_objects",
];

pub const VENDOR_SYMBOL: &[u8] = b"CHERIOT1";

impl Linker {
    pub fn cheriot(&self) -> bool {
        let c = &self.cheri[..self.cheri_length];
        contains(c, b":format :cheriot") && contains(c, b":checked :hardware")
    }

    pub fn compartment_header(&mut self) -> Result<[u8; HEADER_SIZE], Stop> {
        let mut h = [0u8; HEADER_SIZE];
        let base = match self
            .symbols
            .find(&mut self.system, b"__compartment_pcc_start")
        {
            Some(id) => self.global(id)?.address,
            None => 0,
        };
        let text = match self.section_names.find(&mut self.system, b".text") {
            Ok(Some(n)) => n.index,
            _ => NONE,
        };
        let mut i = 0;
        while i < HANDLERS.len() {
            let (name, at) = HANDLERS[i];
            i += 1;
            let mut short = NO_HANDLER as u64;
            if let Some(id) = self.symbols.find(&mut self.system, name) {
                let g = self.global(id)?;
                if g.def != UNDEFINED {
                    if self.handler_output(id)? != Some(text) {
                        return Err(self.error(
                            b"K003",
                            &[b"`", name, b"`: an error handler must be in .text"],
                        ));
                    }
                    short = g.address.wrapping_sub(base);
                    if short >= NO_HANDLER as u64 {
                        return Err(self.error(
                            b"K003",
                            &[
                                b"`",
                                name,
                                b"`: its offset from __compartment_pcc_start does not fit 16 bits",
                            ],
                        ));
                    }
                }
            }
            h[at] = short as u8;
            h[at + 1] = (short >> 8) as u8;
        }
        Ok(h)
    }

    pub fn compartment_local(&mut self, id: u32) -> Result<bool, Stop> {
        if !self.options.compartment {
            return Ok(false);
        }
        let g = self.global(id)?;
        if g.def == UNDEFINED {
            return Ok(false);
        }
        if g.def == LINKER {
            return Ok(true);
        }
        let mut name = [0u8; NAME];
        let n = self.symbols.name(&mut self.system, id, &mut name);
        let s = &name[..n];
        let mut i = 0;
        while i < HANDLERS.len() {
            if s == HANDLERS[i].0 {
                return Ok(self.handler_output(id)?.is_some());
            }
            i += 1;
        }
        Ok(!is_compartment_exported(s))
    }

    pub fn compartment_locals(&mut self, mut next: u32) -> Result<u32, Stop> {
        if !self.options.compartment {
            return Ok(next);
        }
        let mut id = 0;
        while id < self.symbols.length() {
            if self.compartment_local(id)? {
                let mut g = self.global(id)?;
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
        Ok(next)
    }

    pub fn compartment_tables(&mut self) -> Result<(), Stop> {
        if !self.options.compartment {
            return Ok(());
        }
        self.table_part(
            b".compartment_export_table",
            HEADER_SIZE as u64,
            COMPARTMENT_HEADER,
        )?;
        self.table_part(b".compartment_import_table", 8, SWITCHER_SLOT)
    }

    pub fn encodings(&mut self) -> Result<Encodings, Stop> {
        if let Some(e) = self.encodings {
            return Ok(e);
        }
        let directory = self.directory;
        let n = self.directory_length;
        let mut set = Set::new();
        let res = match set.read_operands(&mut self.system, &directory[..n], OPERANDS) {
            Ok(()) => set.read(&mut self.system, &directory[..n], CHERIOT, b"cheriot"),
            Err(p) => Err(p),
        };
        if let Err(p) = res {
            return Err(self.error(
                p.code,
                &[
                    b"CHERIoT's instruction tables could not be read: ",
                    p.text(),
                ],
            ));
        }
        let e = match encodings_of(&set) {
            Some(e) => e,
            None => {
                return Err(self.error(
                    b"K005",
                    &[b"CHERIoT's instruction tables lack auicgp, auipcc, cincaddrimm, sc or csetboundsimm"],
                ));
            }
        };
        self.encodings = Some(e);
        Ok(e)
    }

    fn handler_output(&mut self, id: u32) -> Result<Option<u32>, Stop> {
        let g = self.global(id)?;
        if g.def != IN_SECTION || g.object == NONE {
            return Ok(None);
        }
        let o = self.object(g.object)?;
        if g.section >= o.section_count {
            return Ok(None);
        }
        let p = self.part(o.parts as u32 + g.section)?;
        if p.output == NONE {
            return Ok(None);
        }
        Ok(Some(p.output))
    }

    pub fn handler_parts(&mut self) -> Result<[u32; 2], Stop> {
        let mut parts = [NONE; 2];
        if !self.options.compartment {
            return Ok(parts);
        }
        let mut i = 0;
        while i < HANDLERS.len() {
            let name = HANDLERS[HANDLERS.len() - 1 - i].0;
            if let Some(id) = self.symbols.find(&mut self.system, name) {
                let g = self.global(id)?;
                if g.def == IN_SECTION && g.object != NONE {
                    let o = self.object(g.object)?;
                    if g.section < o.section_count {
                        parts[i] = o.parts as u32 + g.section;
                    }
                }
            }
            i += 1;
        }
        if parts[0] == parts[1] {
            parts[1] = NONE;
        }
        Ok(parts)
    }

    pub fn part_name(&mut self, index: u32, out: &mut [u8]) -> Result<usize, Stop> {
        let p = self.part(index)?;
        let o = self.object(p.object)?;
        let reader = self.reader(&o)?;
        let names = self.elf_section(&o, &reader, o.names)?;
        self.elf_name(&o, &reader, &names, p.name, out)
    }

    fn table_part(&mut self, section: &[u8], size: u64, kind: u8) -> Result<(), Stop> {
        let mut p = Part::new(NONE);
        p.kind = SectionType::Progbits.number();
        p.flags = Flags::ALLOC;
        p.size = size;
        p.align = 8;
        p.state = LIVE;
        p.synthetic = kind;
        let index = self.add_part(&p)?;
        let make = Section::new(SectionType::Progbits.number(), Flags::ALLOC, 8, INPUTS);
        let out = self.output_section(section, &make)?;
        self.add_to_section(out, index)
    }

    pub fn target_flags(&mut self, o: &Object, target: &Target) -> Result<u64, Stop> {
        let id = self.target_output(o, target)?;
        if id == NONE {
            return Ok(0);
        }
        Ok(self.section(id)?.flags)
    }

    pub fn target_output(&mut self, o: &Object, target: &Target) -> Result<u32, Stop> {
        let part = if target.global != NONE {
            let g = self.global(target.global)?;
            if g.object != NONE {
                let owner = self.object(g.object)?;
                if g.section < owner.section_count {
                    owner.parts as u32 + g.section
                } else {
                    NONE
                }
            } else {
                NONE
            }
        } else {
            let sym = target.symbol;
            if sym.section != Symbol::ABSOLUTE
                && sym.section != Symbol::UNDEFINED
                && sym.section < o.section_count
            {
                o.parts as u32 + sym.section
            } else {
                NONE
            }
        };
        if part == NONE {
            return Ok(NONE);
        }
        Ok(self.part(part)?.output)
    }

    pub fn writable(&mut self, o: &Object, target: &Target) -> Result<bool, Stop> {
        let flags = self.target_flags(o, target)?;
        Ok(flags & 2 != 0 && flags & 1 != 0)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn apply(
    relocator: &mut Relocator,
    linker: &mut Linker,
    slots: &mut Slots,
    o: &Object,
    row: &Row,
    r: &Relocation,
    target: &Target,
    value: u64,
    flags: u64,
) -> Result<(), Stop> {
    let number = row.number;
    let at = r.offset;
    let e = linker.encodings()?;
    let v = value as u32 as i32 as i64;
    let plain = number == Number::PCREL_HI20 || number == Number::GOT_HI20;
    if number == Number::CHERIOT_COMPARTMENT_CODE_HI
        || number == Number::CHERIOT_COMPARTMENT_DATA_HI
        || plain
    {
        let (v, cgp) = if plain {
            (v, false)
        } else {
            let (h, f) = match relocator.find_high(linker, at)? {
                Some(h) => h,
                None => high_value(relocator, linker, slots, o, r, target)?,
            };
            (h as u32 as i32 as i64, f & CGP != 0)
        };
        let hi = split(relocator, linker, o, r, v)?.0;
        let insn = relocator.get(linker, at, 4)? as u32;
        let mut word = pack::with_u(insn, hi);
        if !plain {
            word = patch_opcode(&e, word, cgp);
        }
        return relocator.put(linker, at, 4, word as u64);
    }
    if number == Number::CHERIOT_COMPARTMENT_LO_I || number == Number::PCREL_LO12_I {
        let lo = split(relocator, linker, o, r, v)?.1;
        let insn = relocator.get(linker, at, 4)? as u32;
        return relocator.put(linker, at, 4, pack::with_i(insn, lo as u64) as u64);
    }
    if number == Number::CHERIOT_COMPARTMENT_LO_S || number == Number::PCREL_LO12_S {
        if number == Number::CHERIOT_COMPARTMENT_LO_S && flags & CGP == 0 {
            return Err(relocator.bad(linker, o, r, b": there is no pcc-relative LO_S"));
        }
        let lo = split(relocator, linker, o, r, v)?.1;
        let insn = relocator.get(linker, at, 4)? as u32;
        return relocator.put(linker, at, 4, pack::with_s(insn, lo as u64) as u64);
    }
    if number == Number::CHERIOT_COMPARTMENT_SIZE {
        let size = linker.target_size(target)?;
        if size == 0 {
            return Err(relocator.bad(linker, o, r, b": the target has no size"));
        }
        if size > 0xfff {
            return Err(relocator.bad(
                linker,
                o,
                r,
                b": the target's size does not fit 12 bits (bound it from a register)",
            ));
        }
        let insn = relocator.get(linker, at, 4)? as u32;
        return relocator.put(linker, at, 4, pack::with_i(insn, size) as u64);
    }
    let (hi, lo) = split(relocator, linker, o, r, v)?;
    let insn = relocator.get(linker, at, 4)? as u32;
    relocator.put(linker, at, 4, pack::with_u(insn, hi) as u64)?;
    let insn = relocator.get(linker, at + 4, 4)? as u32;
    relocator.put(linker, at + 4, 4, pack::with_i(insn, lo as u64) as u64)
}

pub fn capability_number(linker: &Linker, number: u32) -> bool {
    let cheriot = linker.cheriot();
    if number == Number::CHERI_CAPABILITY || number == Number::CHERI_CAPABILITY_CODE {
        return cheriot;
    }
    if number == Number::CHERI_CAPABILITY_Y {
        return !cheriot;
    }
    true
}

pub fn compartment_group(name: &[u8], out: &mut [u8]) -> usize {
    let mut chosen = name;
    let mut i = if family(name, INITIALISER) {
        GROUPS.len()
    } else {
        0
    };
    while i < GROUPS.len() {
        if family(name, GROUPS[i].0) {
            chosen = GROUPS[i].1;
            break;
        }
        i += 1;
    }
    copy(out, chosen)
}

pub fn compartment_number(number: u32) -> bool {
    number == Number::CHERIOT_COMPARTMENT_CODE_HI
        || number == Number::CHERIOT_COMPARTMENT_LO_I
        || number == Number::CHERIOT_COMPARTMENT_LO_S
        || number == Number::CHERIOT_COMPARTMENT_SIZE
        || number == Number::CHERIOT_COMPARTMENT_DATA_HI
}

pub fn compartment_split(delta: i64) -> Option<(u64, i64)> {
    let lo = if delta < 0 {
        !0x7ff | (delta & 0x7ff)
    } else {
        delta & 0x7ff
    };
    let hi = (delta - lo) >> 11;
    if hi < -(1i64 << 19) || hi >= 1i64 << 19 {
        return None;
    }
    Some(((hi as u64) & 0xfffff, lo))
}

fn contains(text: &[u8], key: &[u8]) -> bool {
    let mut i = 0;
    while i + key.len() <= text.len() {
        if &text[i..i + key.len()] == key {
            return true;
        }
        i += 1;
    }
    false
}

pub fn encodings_of(set: &Set) -> Option<Encodings> {
    let auicgp = set.find(CHERIOT_TABLE, b"auicgp")?;
    let auipcc = set.find(CHERIOT_TABLE, b"auipcc")?;
    let cincaddrimm = set.find(CHERIOT_TABLE, b"cincaddrimm")?;
    let sc = set.find(CHERIOT_TABLE, b"sc")?;
    let csetboundsimm = set.find(CHERIOT_TABLE, b"csetboundsimm")?;
    let imm20 = set.operand(b"imm20")?;
    let imm12 = set.operand(b"imm12")?;
    let imm12s = set.operand(b"imm12s")?;
    if fields(set, auicgp, imm20).count == 0
        || fields(set, cincaddrimm, imm12).count == 0
        || fields(set, sc, imm12s).count == 0
        || fields(set, csetboundsimm, imm12).count == 0
    {
        return None;
    }
    Some(Encodings {
        auicgp: (set.rows[auicgp].matched, set.rows[auicgp].mask),
        auipcc: (set.rows[auipcc].matched, set.rows[auipcc].mask),
    })
}

pub fn high_value(
    relocator: &mut Relocator,
    linker: &mut Linker,
    slots: &mut Slots,
    o: &Object,
    r: &Relocation,
    target: &Target,
) -> Result<(u64, u64), Stop> {
    let a = r.addend as u64;
    let s = relocator
        .symbol(linker, slots, o, r.kind.number(), target, a)?
        .wrapping_add(a);
    let cgp_relative = if linker.firmware.is_some() {
        let f = linker.target_flags(o, target)?;
        f & Flags::ALLOC != 0 && f & Flags::EXECUTE == 0
    } else {
        linker.writable(o, target)?
    };
    if cgp_relative {
        let cgp = match linker.firmware_cgp(o, target)? {
            Some(c) => c,
            None => linker.gp_address()?,
        };
        if cgp == 0 {
            return Err(relocator.bad(
                linker,
                o,
                r,
                b": a cgp-relative global, but __global_pointer$ (cgp) is not defined",
            ));
        }
        return Ok((s.wrapping_sub(cgp), CGP));
    }
    let p = relocator.place(linker, r.offset)?;
    Ok((s.wrapping_sub(p), 0))
}

fn is_compartment_exported(name: &[u8]) -> bool {
    if name.starts_with(b"__export_")
        || name.starts_with(b"__export.")
        || name.starts_with(b"__library_export_")
        || name.starts_with(b"__cheriot_")
        || name.starts_with(b"__sealingkey")
        || name.starts_with(b"__atomic_")
    {
        return true;
    }
    match name {
        b"_start"
        | b"start"
        | b"loader_entry_point"
        | b"memcpy"
        | b"memmove"
        | b"memset"
        | b"memcmp"
        | b"explicit_bzero"
        | b"__divdi3"
        | b"__udivdi3"
        | b"__moddi3"
        | b"__umoddi3"
        | b"__divmoddi4"
        | b"__muldi3"
        | b"__multi3"
        | b"__ashldi3"
        | b"__ashrdi3"
        | b"__lshrdi3"
        | b"__clzsi2"
        | b"__clzdi2"
        | b"__ctzsi2"
        | b"__ctzdi2"
        | b"__ffsdi2"
        | b"__popcountsi2"
        | b"__popcountdi2"
        | b"__absvdi2"
        | b"__addsf3"
        | b"__subsf3"
        | b"__mulsf3"
        | b"__divsf3"
        | b"__adddf3"
        | b"__subdf3"
        | b"__muldf3"
        | b"__divdf3"
        | b"__floatsisf"
        | b"__floatsidf"
        | b"__floatunsisf"
        | b"__floatunsidf"
        | b"__fixsfsi"
        | b"__fixdfsi"
        | b"__fixunssfsi"
        | b"__fixunsdfsi"
        | b"__extendsfdf2"
        | b"__truncdfsf2"
        | b"__eqsf2"
        | b"__nesf2"
        | b"__ltsf2"
        | b"__lesf2"
        | b"__gtsf2"
        | b"__gesf2"
        | b"__eqdf2"
        | b"__nedf2"
        | b"__ltdf2"
        | b"__ledf2"
        | b"__gtdf2"
        | b"__gedf2"
        | b"__unordsf2"
        | b"__unorddf2" => true,
        _ => false,
    }
}

pub fn patch_opcode(e: &Encodings, insn: u32, cgp: bool) -> u32 {
    let (matched, mask) = if cgp { e.auicgp } else { e.auipcc };
    (insn & !mask) | (matched & mask)
}

fn split(
    relocator: &mut Relocator,
    linker: &mut Linker,
    o: &Object,
    r: &Relocation,
    v: i64,
) -> Result<(u64, i64), Stop> {
    match compartment_split(v) {
        Some(x) => Ok(x),
        None => Err(relocator.bad(
            linker,
            o,
            r,
            b": the cgp- or pcc-relative offset does not fit",
        )),
    }
}

pub fn takes(linker: &Linker, row: &Row) -> bool {
    if row.family == Family::Compartment {
        return true;
    }
    if !linker.cheriot() {
        return false;
    }
    let n = row.number;
    n == Number::CALL
        || n == Number::CALL_PLT
        || n == Number::GOT_HI20
        || n == Number::PCREL_HI20
        || n == Number::PCREL_LO12_I
        || n == Number::PCREL_LO12_S
}

pub fn vendor_pair(
    linker: &mut Linker,
    o: &Object,
    reader: &cap_common_elf::reader::Reader,
    r: &Relocation,
    vendor: &mut Option<u64>,
) -> Result<(), Stop> {
    let number = r.kind.number();
    let after = *vendor == Some(r.offset);
    *vendor = None;
    if number == Number::VENDOR {
        if linker.symbol_named(o, reader, r.symbol, VENDOR_SYMBOL)? {
            *vendor = Some(r.offset);
        }
        return Ok(());
    }
    if compartment_number(number) && !after {
        let mut name = [0u8; 256];
        let n = linker.object_name(o, &mut name);
        return Err(linker.error(
            b"K007",
            &[
                &name[..n],
                b": a CHERIoT compartment relocation without the R_RISCV_VENDOR naming CHERIOT1 just before it at the same offset",
            ],
        ));
    }
    Ok(())
}

pub fn vendor_symbol(name: &[u8]) -> bool {
    name == crate::capability::VENDOR_SYMBOL || name == VENDOR_SYMBOL
}
