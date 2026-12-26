// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! RISC-V `-msave-restore` millicode prologue/epilogue stub synthesis
//! (`__riscv_save_0..11` / `__riscv_restore_0..11`, `LISP-011`).
//!
//! Zero bytes are emitted unless an input object references a millicode stub.

use cap_common::text::number::{align_up, decimal};
use cap_common_elf::field::Field;
use cap_common_elf::flags::Flags;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::symbol::Symbol;
use cap_common_riscv::capability::Format;
use cap_common_riscv::encoding::pack;
use cap_common_riscv::encoding::registers::{CALLEE_SAVED, RA, SP, T0, ZERO};

use crate::image::Image;
use crate::linker::{Linker, NONE, Stop};
use crate::part::{LIVE, Part};
use crate::section::{INPUTS, Section};
use crate::symbols::{IN_SECTION, UNDEFINED};

pub const MILLICODE_SAVE_BASE: u8 = 16;
pub const MILLICODE_RESTORE_BASE: u8 = 32;

const S0_REG: u8 = 8;

fn reg_for_s(idx: u8) -> u32 {
    if idx == 0 {
        S0_REG as u32
    } else {
        CALLEE_SAVED[(idx - 1) as usize] as u32
    }
}

fn enc_i(base: u32, rd: u32, rs1: u32, imm: i64) -> u32 {
    base | ((rd & 31) << 7) | ((rs1 & 31) << 15) | pack::i(imm as u64)
}

fn enc_s(base: u32, rs1: u32, rs2: u32, imm: i64) -> u32 {
    base | ((rs1 & 31) << 15) | ((rs2 & 31) << 20) | pack::s(imm as u64)
}

fn stub_unit_and_align(linker: &Linker) -> (u64, u64) {
    match linker.capability_format() {
        Some(Format::Cheriot) => (8, 16),
        Some(Format::Y) => (16, 16),
        None => {
            let word = (linker.bits as u64) / 8;
            (word, 16)
        }
    }
}

pub fn stub_size(k: u8) -> u64 {
    // sp-adjust (1) + ra (1) + s0..sk (k+1) + jr/ret (1) = k + 4 instructions * 4 bytes
    (k as u64 + 4) * 4
}

pub fn stub_bytes(linker: &Linker, synthetic: u8, out: &mut [u8; 64]) -> usize {
    let (save, k) = if (MILLICODE_SAVE_BASE..MILLICODE_SAVE_BASE + 12).contains(&synthetic) {
        (true, synthetic - MILLICODE_SAVE_BASE)
    } else if (MILLICODE_RESTORE_BASE..MILLICODE_RESTORE_BASE + 12).contains(&synthetic) {
        (false, synthetic - MILLICODE_RESTORE_BASE)
    } else {
        return 0;
    };
    let (unit, frame_align) = stub_unit_and_align(linker);
    let frame = align_up((k as u64 + 2) * unit, frame_align) as i64;
    let (addi_base, store_base, load_base) = match linker.capability_format() {
        Some(Format::Cheriot) => (0x0000_105b_u32, 0x0000_3023_u32, 0x0000_3003_u32),
        Some(Format::Y) => (0x0000_407b_u32, 0x0000_207b_u32, 0x0000_107b_u32),
        None => {
            if linker.bits == 64 {
                (pack::OP_IMM, 0x0000_3023_u32, 0x0000_3003_u32)
            } else {
                (pack::OP_IMM, 0x0000_2023_u32, 0x0000_2003_u32)
            }
        }
    };
    let mut pos = 0usize;
    let sp = SP as u32;
    let ra = RA as u32;
    let t0 = T0 as u32;
    let zero = ZERO as u32;

    if save {
        // sp = sp - frame
        Field::put32(out, pos, enc_i(addi_base, sp, sp, -frame));
        pos += 4;
        // store ra at frame - unit
        Field::put32(out, pos, enc_s(store_base, sp, ra, frame - unit as i64));
        pos += 4;
        // store s0..sk at frame - (2 + j) * unit
        let mut j = 0u8;
        while j <= k {
            let off = frame - (2 + j as i64) * unit as i64;
            Field::put32(out, pos, enc_s(store_base, sp, reg_for_s(j), off));
            pos += 4;
            j += 1;
        }
        // jalr zero, t0, 0
        Field::put32(out, pos, enc_i(pack::JALR, zero, t0, 0));
        pos += 4;
    } else {
        // load ra at frame - unit
        Field::put32(out, pos, enc_i(load_base, ra, sp, frame - unit as i64));
        pos += 4;
        // load s0..sk at frame - (2 + j) * unit
        let mut j = 0u8;
        while j <= k {
            let off = frame - (2 + j as i64) * unit as i64;
            Field::put32(out, pos, enc_i(load_base, reg_for_s(j), sp, off));
            pos += 4;
            j += 1;
        }
        // sp = sp + frame
        Field::put32(out, pos, enc_i(addi_base, sp, sp, frame));
        pos += 4;
        // jalr zero, ra, 0 (ret)
        Field::put32(out, pos, enc_i(pack::JALR, zero, ra, 0));
        pos += 4;
    }
    pos
}

pub fn is_millicode_synthetic(s: u8) -> bool {
    (MILLICODE_SAVE_BASE..MILLICODE_SAVE_BASE + 12).contains(&s)
        || (MILLICODE_RESTORE_BASE..MILLICODE_RESTORE_BASE + 12).contains(&s)
}

fn stub_name(save: bool, k: u8, out: &mut [u8; 32]) -> usize {
    let prefix: &[u8] = if save {
        b"__riscv_save_"
    } else {
        b"__riscv_restore_"
    };
    out[..prefix.len()].copy_from_slice(prefix);
    let mut d = [0u8; 8];
    let dl = decimal(k as u64, &mut d);
    out[prefix.len()..prefix.len() + dl].copy_from_slice(&d[..dl]);
    prefix.len() + dl
}

impl Linker {
    /// Synthesize referenced `__riscv_save_*` / `__riscv_restore_*` millicode stubs
    /// into `.text` before symbol/relocation scanning (`LISP-011`).
    pub fn synthesize_millicode(&mut self) -> Result<(), Stop> {
        if self.options.image == Image::Relocatable && !self.options.compartment {
            return Ok(());
        }
        let mut mode = 0u8;
        while mode < 2 {
            let save = mode == 0;
            let mut k = 0u8;
            while k < 12 {
                let mut name = [0u8; 32];
                let nl = stub_name(save, k, &mut name);
                if let Some(id) = self.symbols.find(&mut self.system, &name[..nl]) {
                    let g = self.global(id)?;
                    if g.def == UNDEFINED {
                        let size = stub_size(k);
                        let mut p = Part::new(NONE);
                        p.kind = SectionType::Progbits.number();
                        p.flags = Flags::ALLOC | Flags::EXECUTE;
                        p.size = size;
                        p.align = 4;
                        p.state = LIVE;
                        p.synthetic = if save {
                            MILLICODE_SAVE_BASE + k
                        } else {
                            MILLICODE_RESTORE_BASE + k
                        };
                        let part_index = self.add_part(&p)?;
                        let make = Section::new(
                            SectionType::Progbits.number(),
                            Flags::ALLOC | Flags::EXECUTE,
                            4,
                            INPUTS,
                        );
                        let out = self.output_section(b".text", &make)?;
                        self.add_to_section(out, part_index)?;
                        let mut sym = g;
                        sym.def = IN_SECTION;
                        sym.object = NONE;
                        sym.section = part_index;
                        sym.value = 0;
                        sym.size = size;
                        sym.kind = Symbol::FUNCTION;
                        sym.binding = 1;
                        self.set_global(id, &sym)?;
                    }
                }
                k += 1;
            }
            mode += 1;
        }
        Ok(())
    }
}
