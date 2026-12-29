// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common_elf::binding::Binding;
use cap_common_elf::reader::Reader;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::relocation_type::RelocationType;
use cap_common_elf::section::Section;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::symbol::Symbol;
use crate::plan::Operation;
use crate::print::Out;
use crate::problem::Problems;
use crate::resolve::Resolved;
use crate::value::{Stop, Store};
use super::kconfig::{kconfig_on, kconfig_u64, open_write};

const MAX_ISR_ENTRIES: usize = 64;

#[derive(Clone, Copy)]
struct IsrEntry {
    table_idx: usize,
    func: [u8; 128],
    func_len: usize,
    func_addend: i64,
    param: [u8; 128],
    param_len: usize,
    param_addend: i64,
    param_val: u64,
}

impl IsrEntry {
    const EMPTY: IsrEntry = IsrEntry {
        table_idx: 0,
        func: [0; 128],
        func_len: 0,
        func_addend: 0,
        param: [0; 128],
        param_len: 0,
        param_addend: 0,
        param_val: 0,
    };
}

#[allow(clippy::too_many_arguments)]
fn compute_isr_index(
    irq: u32,
    start_vec: usize,
    multi: bool,
    bits1: u32,
    bits2: u32,
    has_lvl2: bool,
    lvl2_base: usize,
    max_per: usize,
    lvl2_offsets: &[u64; 8],
) -> usize {
    if !multi {
        return (irq as usize).saturating_sub(start_vec);
    }
    let mask1 = (1u32 << bits1) - 1;
    let mask2 = ((1u32 << bits2) - 1) << bits1;
    let irq1 = (irq & mask1) as usize;
    let irq2 = ((irq & mask2) >> bits1) as usize;
    if irq2 != 0 && has_lvl2 {
        let mut aggr = 0usize;
        let mut i = 0;
        while i < 8 {
            if lvl2_offsets[i] as usize == irq1 {
                aggr = i;
                break;
            }
            i += 1;
        }
        return (lvl2_base + max_per * aggr + irq2 - 1).saturating_sub(start_vec);
    }
    irq1.saturating_sub(start_vec)
}

fn contains_sub(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || hay.len() < needle.len() {
        return false;
    }
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if &hay[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

fn contains_y_ext(target: &[u8]) -> bool {
    let mut i = 0;
    while i < target.len() && target[i] != b'_' && target[i] != b'-' {
        if target[i] == b'y' {
            return true;
        }
        i += 1;
    }
    false
}

fn emit_int_slot(system: &mut System, out: &mut Out, ptr_size: u64, val: u64) {
    if ptr_size == 16 {
        out.put(system, b"(.dword ");
        out.number(system, val);
        out.put(system, b")\n(.zero 8)\n");
    } else if ptr_size == 8 {
        out.put(system, b"(.dword ");
        out.number(system, val);
        out.put(system, b")\n");
    } else {
        out.put(system, b"(.word ");
        out.number(system, val);
        out.put(system, b")\n");
    }
}

fn emit_ptr_directive(system: &mut System, out: &mut Out, dir: &[u8], sym: &[u8], addend: i64) {
    out.put(system, b"(");
    out.put(system, dir);
    out.put(system, b" ");
    if addend != 0 {
        out.put(system, b"(+ ");
        out.put(system, sym);
        out.put(system, b" ");
        if addend < 0 {
            out.put(system, b"-");
            out.number(system, addend.unsigned_abs());
        } else {
            out.number(system, addend as u64);
        }
        out.put(system, b")");
    } else {
        out.put(system, sym);
    }
    out.put(system, b")\n");
}

#[allow(clippy::too_many_arguments)]
fn find_reloc_sym(
    reader: &Reader,
    system: &mut System,
    input: &mut Input,
    symtab: &Section,
    strtab: &Section,
    rels: &[Relocation],
    target_off: u64,
    out: &mut [u8; 128],
) -> Option<(usize, i64)> {
    let mut i = 0;
    while i < rels.len() {
        if rels[i].offset == target_off {
            let mut sym = [Symbol::new(0, Binding::Local, 0, 0, 0); 1];
            if reader
                .symbols(system, input, symtab, rels[i].symbol as u64, &mut sym)
                .ok()?
                == 1
            {
                let n = reader.name(system, input, strtab, sym[0].name, out).ok()?;
                return Some((n, rels[i].addend));
            }
        }
        i += 1;
    }
    None
}

pub(super) fn generate_isr_tables(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    resolved: &Resolved,
    op: &Operation,
    target: &[u8],
) -> Result<bool, Stop> {
    let dst_path = op.outputs.get(0);
    let num_irqs = kconfig_u64(store, resolved, b":CONFIG_NUM_IRQS", 64) as usize;
    let start_vec = kconfig_u64(store, resolved, b":CONFIG_GEN_IRQ_START_VECTOR", 0) as usize;
    let multi = kconfig_on(store, resolved, b":CONFIG_MULTI_LEVEL_INTERRUPTS");
    let bits1 = kconfig_u64(store, resolved, b":CONFIG_1ST_LEVEL_INTERRUPT_BITS", 8) as u32;
    let bits2 = kconfig_u64(store, resolved, b":CONFIG_2ND_LEVEL_INTERRUPT_BITS", 8) as u32;
    let has_lvl2 = kconfig_on(store, resolved, b":CONFIG_2ND_LEVEL_INTERRUPTS");
    let lvl2_base = kconfig_u64(store, resolved, b":CONFIG_2ND_LVL_ISR_TBL_OFFSET", 0) as usize;
    let max_per = kconfig_u64(store, resolved, b":CONFIG_MAX_IRQ_PER_AGGREGATOR", 0) as usize;
    let lvl2_offsets: [u64; 8] = [
        kconfig_u64(store, resolved, b":CONFIG_2ND_LVL_INTR_00_OFFSET", 0),
        kconfig_u64(store, resolved, b":CONFIG_2ND_LVL_INTR_01_OFFSET", 0),
        kconfig_u64(store, resolved, b":CONFIG_2ND_LVL_INTR_02_OFFSET", 0),
        kconfig_u64(store, resolved, b":CONFIG_2ND_LVL_INTR_03_OFFSET", 0),
        kconfig_u64(store, resolved, b":CONFIG_2ND_LVL_INTR_04_OFFSET", 0),
        kconfig_u64(store, resolved, b":CONFIG_2ND_LVL_INTR_05_OFFSET", 0),
        kconfig_u64(store, resolved, b":CONFIG_2ND_LVL_INTR_06_OFFSET", 0),
        kconfig_u64(store, resolved, b":CONFIG_2ND_LVL_INTR_07_OFFSET", 0),
    ];

    let is_64 = target_is_64(target);
    let purecap = target_is_purecap(target);
    let (entry_size, func_off, param_off): (usize, u64, u64) = match (is_64, purecap) {
        (true, true) => (48, 16, 32),
        (true, false) => (24, 8, 16),
        (false, true) => (24, 8, 16),
        (false, false) => (16, 8, 12),
    };

    let mut entries = [IsrEntry::EMPTY; MAX_ISR_ENTRIES];
    let mut entry_count = 0usize;

    let mut i = 0;
    while i < op.inputs.count() {
        let obj_path = op.inputs.get(i);
        scan_object_intlist(
            system,
            obj_path,
            entry_size,
            func_off,
            param_off,
            start_vec,
            multi,
            bits1,
            bits2,
            has_lvl2,
            lvl2_base,
            max_per,
            &lvl2_offsets,
            &mut entries,
            &mut entry_count,
        );
        i += 1;
    }

    let file = match open_write(system, store, problems, op, dst_path) {
        Some(f) => f,
        None => return Ok(false),
    };
    let mut out = Out::new(file);
    let ptr_size: u64 = match (is_64, purecap) {
        (true, true) => 16,
        (true, false) => 8,
        (false, true) => 8,
        (false, false) => 4,
    };
    let align_pow: u64 = if ptr_size == 16 {
        4
    } else if ptr_size == 8 {
        3
    } else {
        2
    };
    let ptr_dir: &[u8] = if purecap {
        b".capability"
    } else if is_64 {
        b".dword"
    } else {
        b".word"
    };
    let total_size = (num_irqs as u64) * ptr_size * 2;

    out.put(
        system,
        b";; Generated by cap-make from assembled .intList sections.\n",
    );
    out.put(
        system,
        b"(.section \".gnu.linkonce.sw_isr_table\" {:flags \"aw\"})\n",
    );
    out.put(system, b"(.align ");
    out.number(system, align_pow);
    out.put(
        system,
        b")\n(.globl _sw_isr_table)\n(.type _sw_isr_table object)\n(label _sw_isr_table)\n",
    );

    let mut slot = 0usize;
    while slot < num_irqs {
        let mut found: Option<usize> = None;
        let mut k = 0;
        while k < entry_count {
            if entries[k].table_idx == slot {
                found = Some(k);
                break;
            }
            k += 1;
        }
        match found {
            Some(idx) => {
                let e = &entries[idx];
                if e.param_len > 0 {
                    emit_ptr_directive(
                        system,
                        &mut out,
                        ptr_dir,
                        &e.param[..e.param_len],
                        e.param_addend,
                    );
                } else if e.param_val == 0 {
                    out.put(system, b"(.zero ");
                    out.number(system, ptr_size);
                    out.put(system, b")\n");
                } else {
                    emit_int_slot(system, &mut out, ptr_size, e.param_val);
                }
                if e.func_len > 0 {
                    emit_ptr_directive(
                        system,
                        &mut out,
                        ptr_dir,
                        &e.func[..e.func_len],
                        e.func_addend,
                    );
                } else {
                    emit_ptr_directive(system, &mut out, ptr_dir, b"z_irq_spurious", 0);
                }
            }
            None => {
                out.put(system, b"(.zero ");
                out.number(system, ptr_size);
                out.put(system, b")\n");
                emit_ptr_directive(system, &mut out, ptr_dir, b"z_irq_spurious", 0);
            }
        }
        slot += 1;
    }

    out.put(system, b"(.size _sw_isr_table ");
    out.number(system, total_size);
    out.put(system, b")\n");
    out.flush(system);
    let ok = !out.failed;
    system.close(file);
    Ok(ok)
}

#[allow(clippy::too_many_arguments)]
fn scan_object_intlist(
    system: &mut System,
    obj_path: &[u8],
    entry_size: usize,
    func_off: u64,
    param_off: u64,
    start_vec: usize,
    multi: bool,
    bits1: u32,
    bits2: u32,
    has_lvl2: bool,
    lvl2_base: usize,
    max_per: usize,
    lvl2_offsets: &[u64; 8],
    entries: &mut [IsrEntry; MAX_ISR_ENTRIES],
    entry_count: &mut usize,
) {
    let f = match system.open(obj_path, Access::Read) {
        Ok(f) => f,
        Err(_) => return,
    };
    let mut input = match Input::new(system, f, None, 2) {
        Ok(i) => i,
        Err(_) => {
            system.close(f);
            return;
        }
    };
    let reader = match Reader::new(system, &mut input, 0) {
        Ok(r) => r,
        Err(_) => {
            input.finish();
            system.close(f);
            return;
        }
    };
    let header = reader.header();
    let names = match reader.section(system, &mut input, header.names) {
        Ok(s) => s,
        Err(_) => {
            input.finish();
            system.close(f);
            return;
        }
    };

    let mut symtab_sec = None;
    let mut strtab_sec = None;
    let mut si = 1u32;
    while si < header.section_count {
        if let Ok(sec) = reader.section(system, &mut input, si)
            && sec.kind == SectionType::Symtab
            && let Ok(st) = reader.section(system, &mut input, sec.link)
        {
            symtab_sec = Some(sec);
            strtab_sec = Some(st);
            break;
        }
        si += 1;
    }

    let mut sec_idx = 1u32;
    while sec_idx < header.section_count {
        let sec = match reader.section(system, &mut input, sec_idx) {
            Ok(s) => s,
            Err(_) => {
                sec_idx += 1;
                continue;
            }
        };
        let mut sname = [0u8; 128];
        let sn = reader
            .name(system, &mut input, &names, sec.name, &mut sname)
            .unwrap_or(0);
        let is_intlist = &sname[..sn] == b".intList" || sname[..sn].starts_with(b".intList.");
        if !is_intlist || sec.size == 0 || sec.kind == SectionType::Nobits {
            sec_idx += 1;
            continue;
        }

        let mut rela_sec = None;
        let mut ri = 1u32;
        while ri < header.section_count {
            if let Ok(rs) = reader.section(system, &mut input, ri)
                && rs.kind == SectionType::Rela
                && rs.info == sec_idx
            {
                rela_sec = Some(rs);
                break;
            }
            ri += 1;
        }

        let mut rels = [Relocation::new(0, 0, RelocationType::from_number(0), 0); 64];
        let rel_count = match rela_sec {
            Some(rs) => reader
                .relocations(system, &mut input, &rs, 0, &mut rels)
                .unwrap_or(0),
            None => 0,
        };

        let mut off = 0u64;
        while off + (entry_size as u64) <= sec.size {
            let mut raw = [0u8; 48];
            if reader
                .bytes(system, &mut input, sec.offset + off, &mut raw[..entry_size])
                .is_err()
            {
                break;
            }
            let irq = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
            let flags = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
            if (flags & 1) == 0 && *entry_count < MAX_ISR_ENTRIES {
                let table_idx = compute_isr_index(
                    irq,
                    start_vec,
                    multi,
                    bits1,
                    bits2,
                    has_lvl2,
                    lvl2_base,
                    max_per,
                    lvl2_offsets,
                );
                let mut e = IsrEntry::EMPTY;
                e.table_idx = table_idx;
                if let (Some(st), Some(strt)) = (symtab_sec, strtab_sec) {
                    if let Some((sym_len, addend)) = find_reloc_sym(
                        &reader,
                        system,
                        &mut input,
                        &st,
                        &strt,
                        &rels[..rel_count],
                        off + func_off,
                        &mut e.func,
                    ) {
                        e.func_len = sym_len;
                        e.func_addend = addend;
                    }
                    if let Some((sym_len, addend)) = find_reloc_sym(
                        &reader,
                        system,
                        &mut input,
                        &st,
                        &strt,
                        &rels[..rel_count],
                        off + param_off,
                        &mut e.param,
                    ) {
                        e.param_len = sym_len;
                        e.param_addend = addend;
                    } else if param_off as usize + 8 <= entry_size {
                        let po = param_off as usize;
                        e.param_val = u64::from_le_bytes([
                            raw[po],
                            raw[po + 1],
                            raw[po + 2],
                            raw[po + 3],
                            raw[po + 4],
                            raw[po + 5],
                            raw[po + 6],
                            raw[po + 7],
                        ]);
                    }
                }
                entries[*entry_count] = e;
                *entry_count += 1;
            }
            off += entry_size as u64;
        }
        sec_idx += 1;
    }

    input.finish();
    system.close(f);
}

fn target_is_64(target: &[u8]) -> bool {
    target.starts_with(b"rv64")
}

fn target_is_purecap(target: &[u8]) -> bool {
    if contains_sub(target, b"hybrid") || contains_sub(target, b"softcaps") {
        return false;
    }
    contains_sub(target, b"xcheriot") || contains_y_ext(target)
}
