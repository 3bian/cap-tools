// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Compressed `C` / `Zcy` / CHERIoT capability encoding selection and duplicate
//! read-only constant-pool merging (`OPTC-008`, `OPTC-005`, `OPTC-TST-004`).
//!
//! Preserves natural capability alignment (16B on RV64Y, 8B on RV32Y/CHERIoT),
//! never merges writable/MMIO/relocation-bearing constants, and never degrades
//! non-integral capability provenance.

use cap_common::target::capabilities::Format as CapFormat;
use cap_common::target::target::Target;

/// Compressed encoding rewrite candidate returned by `select_compressed`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CompressedForm {
    pub op: &'static [u8],
    /// Which operand indices from the original instruction to keep (max 3).
    pub keep_count: usize,
    pub keep: [usize; 3],
    /// Whether operand 1 is a `(mem base off)` whose `off` should be extracted as the final immediate.
    pub mem_sp_imm: bool,
    pub mem_reg_imm: bool,
}

fn is_prime_reg(r: u8) -> bool {
    (8..=15).contains(&r)
}

pub fn target_has_c(target: &Target) -> bool {
    target.isa.extensions.has(b"c") || target.isa.extensions.has(b"zca")
}

pub fn target_has_zcy(target: &Target) -> bool {
    target.isa.extensions.has(b"zcy")
}

pub fn target_is_cheriot(target: &Target) -> bool {
    target.capabilities.format == CapFormat::Cheriot
}

pub fn target_is_purecap(target: &Target) -> bool {
    target.capabilities.purecap()
}

/// Natural capability alignment in bytes (`OPTC-005`): 16B on RV64Y, 8B on RV32Y/CHERIoT.
pub fn natural_cap_align(target: &Target) -> u64 {
    match target.capabilities.format {
        CapFormat::Y => {
            if target.base.bits() == 64 {
                16
            } else {
                8
            }
        }
        CapFormat::Cheriot => 8,
        CapFormat::None => {
            if target.base.bits() == 64 {
                8
            } else {
                4
            }
        }
    }
}

/// Select a 16-bit compressed `C` / `Zcy` / CHERIoT instruction when the target
/// supports it and register, immediate, and capability-alignment constraints fit.
#[allow(clippy::too_many_arguments)]
pub fn select_compressed(
    target: &Target,
    op: &[u8],
    r0: Option<u8>,
    r1: Option<u8>,
    r2: Option<u8>,
    imm: Option<i64>,
    mem_base: Option<u8>,
    mem_off: Option<i64>,
) -> Option<CompressedForm> {
    let has_c = target_has_c(target);
    let has_zcy = target_has_zcy(target);
    let is_rv64 = target.base.bits() == 64;
    let is_cheriot = target_is_cheriot(target);
    let purecap = target_is_purecap(target);

    // 1. RV64Y Zcy compressed capability load/store (`c.ly`, `c.sy`, `c.lysp`, `c.sysp`)
    // Strict 16-byte capability alignment check!
    if has_zcy && is_rv64 {
        if op == b"ly"
            && let (Some(cd), Some(base), Some(off)) = (r0, mem_base, mem_off)
            && off >= 0
            && off % 16 == 0
        {
            if base == 2 && cd != 0 && off <= 1008 {
                return Some(CompressedForm {
                    op: b"c.lysp",
                    keep_count: 1,
                    keep: [0, 0, 0],
                    mem_sp_imm: true,
                    mem_reg_imm: false,
                });
            }
            if is_prime_reg(cd) && is_prime_reg(base) && off <= 496 {
                return Some(CompressedForm {
                    op: b"c.ly",
                    keep_count: 1,
                    keep: [0, 0, 0],
                    mem_sp_imm: false,
                    mem_reg_imm: true,
                });
            }
        }
        if op == b"sy"
            && let (Some(cs2), Some(base), Some(off)) = (r0, mem_base, mem_off)
            && off >= 0
            && off % 16 == 0
        {
            if base == 2 && off <= 1008 {
                return Some(CompressedForm {
                    op: b"c.sysp",
                    keep_count: 1,
                    keep: [0, 0, 0],
                    mem_sp_imm: true,
                    mem_reg_imm: false,
                });
            }
            if is_prime_reg(cs2) && is_prime_reg(base) && off <= 496 {
                return Some(CompressedForm {
                    op: b"c.sy",
                    keep_count: 1,
                    keep: [0, 0, 0],
                    mem_sp_imm: false,
                    mem_reg_imm: true,
                });
            }
        }
    }

    // 2. CHERIoT compressed capability load/store/jump (`c.clc`, `c.csc`, `c.clcsp`, `c.cscsp`, `c.cjr`)
    // Strict 8-byte capability alignment check!
    if is_cheriot && has_c {
        if op == b"lc"
            && let (Some(cd), Some(base), Some(off)) = (r0, mem_base, mem_off)
            && off >= 0
            && off % 8 == 0
        {
            if base == 2 && cd != 0 && off <= 504 {
                return Some(CompressedForm {
                    op: b"c.clcsp",
                    keep_count: 1,
                    keep: [0, 0, 0],
                    mem_sp_imm: true,
                    mem_reg_imm: false,
                });
            }
            if is_prime_reg(cd) && is_prime_reg(base) && off <= 248 {
                return Some(CompressedForm {
                    op: b"c.clc",
                    keep_count: 1,
                    keep: [0, 0, 0],
                    mem_sp_imm: false,
                    mem_reg_imm: true,
                });
            }
        }
        if op == b"sc"
            && let (Some(cs2), Some(base), Some(off)) = (r0, mem_base, mem_off)
            && off >= 0
            && off % 8 == 0
        {
            if base == 2 && off <= 504 {
                return Some(CompressedForm {
                    op: b"c.cscsp",
                    keep_count: 1,
                    keep: [0, 0, 0],
                    mem_sp_imm: true,
                    mem_reg_imm: false,
                });
            }
            if is_prime_reg(cs2) && is_prime_reg(base) && off <= 248 {
                return Some(CompressedForm {
                    op: b"c.csc",
                    keep_count: 1,
                    keep: [0, 0, 0],
                    mem_sp_imm: false,
                    mem_reg_imm: true,
                });
            }
        }
        if op == b"cjalr"
            && r0 == Some(0)
            && let Some(cs1) = r1
            && cs1 != 0
            && imm == Some(0)
        {
            return Some(CompressedForm {
                op: b"c.cjr",
                keep_count: 1,
                keep: [1, 0, 0],
                mem_sp_imm: false,
                mem_reg_imm: false,
            });
        }
    }

    if !has_c {
        return None;
    }

    // 3. Standard RISC-V C compressed ALU / stack / jump instructions.
    if op == b"addi"
        && let (Some(rd), Some(rs1), Some(k)) = (r0, r1, imm)
    {
        if rd != 0 && rs1 == 0 && (-32..=31).contains(&k) {
            return Some(CompressedForm {
                op: b"c.li",
                keep_count: 2,
                keep: [0, 2, 0],
                mem_sp_imm: false,
                mem_reg_imm: false,
            });
        }
        if rd != 0 && rd == rs1 && k != 0 && (-32..=31).contains(&k) {
            return Some(CompressedForm {
                op: b"c.addi",
                keep_count: 2,
                keep: [0, 2, 0],
                mem_sp_imm: false,
                mem_reg_imm: false,
            });
        }
        // Only compress `(addi rd rs 0)` -> `(c.mv rd rs)` on non-capability targets
        // so capability tag-clearing semantics (`OPTC-005`) are never altered!
        if !purecap && rd != 0 && rs1 != 0 && k == 0 {
            return Some(CompressedForm {
                op: b"c.mv",
                keep_count: 2,
                keep: [0, 1, 0],
                mem_sp_imm: false,
                mem_reg_imm: false,
            });
        }
    }
    if op == b"add"
        && let (Some(rd), Some(rs1), Some(rs2)) = (r0, r1, r2)
        && rd != 0
        && rs2 != 0
        && rd == rs1
    {
        return Some(CompressedForm {
            op: b"c.add",
            keep_count: 2,
            keep: [0, 2, 0],
            mem_sp_imm: false,
            mem_reg_imm: false,
        });
    }
    if (op == b"sub" || op == b"and" || op == b"or" || op == b"xor")
        && let (Some(rd), Some(rs1), Some(rs2)) = (r0, r1, r2)
        && rd == rs1
        && is_prime_reg(rd)
        && is_prime_reg(rs2)
    {
        let cop: &'static [u8] = if op == b"sub" {
            b"c.sub"
        } else if op == b"and" {
            b"c.and"
        } else if op == b"or" {
            b"c.or"
        } else {
            b"c.xor"
        };
        return Some(CompressedForm {
            op: cop,
            keep_count: 2,
            keep: [0, 2, 0],
            mem_sp_imm: false,
            mem_reg_imm: false,
        });
    }
    if op == b"lw"
        && let (Some(rd), Some(base), Some(off)) = (r0, mem_base, mem_off)
        && off >= 0
        && off % 4 == 0
    {
        if base == 2 && rd != 0 && off <= 252 {
            return Some(CompressedForm {
                op: b"c.lwsp",
                keep_count: 1,
                keep: [0, 0, 0],
                mem_sp_imm: true,
                mem_reg_imm: false,
            });
        }
        if is_prime_reg(rd) && is_prime_reg(base) && off <= 124 {
            return Some(CompressedForm {
                op: b"c.lw",
                keep_count: 1,
                keep: [0, 0, 0],
                mem_sp_imm: false,
                mem_reg_imm: true,
            });
        }
    }
    if op == b"sw"
        && let (Some(rs2), Some(base), Some(off)) = (r0, mem_base, mem_off)
        && off >= 0
        && off % 4 == 0
    {
        if base == 2 && off <= 252 {
            return Some(CompressedForm {
                op: b"c.swsp",
                keep_count: 1,
                keep: [0, 0, 0],
                mem_sp_imm: true,
                mem_reg_imm: false,
            });
        }
        if is_prime_reg(rs2) && is_prime_reg(base) && off <= 124 {
            return Some(CompressedForm {
                op: b"c.sw",
                keep_count: 1,
                keep: [0, 0, 0],
                mem_sp_imm: false,
                mem_reg_imm: true,
            });
        }
    }
    if is_rv64
        && op == b"ld"
        && let (Some(rd), Some(base), Some(off)) = (r0, mem_base, mem_off)
        && off >= 0
        && off % 8 == 0
    {
        if base == 2 && rd != 0 && off <= 504 {
            return Some(CompressedForm {
                op: b"c.ldsp",
                keep_count: 1,
                keep: [0, 0, 0],
                mem_sp_imm: true,
                mem_reg_imm: false,
            });
        }
        if is_prime_reg(rd) && is_prime_reg(base) && off <= 248 {
            return Some(CompressedForm {
                op: b"c.ld",
                keep_count: 1,
                keep: [0, 0, 0],
                mem_sp_imm: false,
                mem_reg_imm: true,
            });
        }
    }
    if is_rv64
        && op == b"sd"
        && let (Some(rs2), Some(base), Some(off)) = (r0, mem_base, mem_off)
        && off >= 0
        && off % 8 == 0
    {
        if base == 2 && off <= 504 {
            return Some(CompressedForm {
                op: b"c.sdsp",
                keep_count: 1,
                keep: [0, 0, 0],
                mem_sp_imm: true,
                mem_reg_imm: false,
            });
        }
        if is_prime_reg(rs2) && is_prime_reg(base) && off <= 248 {
            return Some(CompressedForm {
                op: b"c.sd",
                keep_count: 1,
                keep: [0, 0, 0],
                mem_sp_imm: false,
                mem_reg_imm: true,
            });
        }
    }
    if !is_cheriot
        && op == b"jalr"
        && r0 == Some(0)
        && let Some(rs1) = r1
        && rs1 != 0
        && imm == Some(0)
    {
        return Some(CompressedForm {
            op: b"c.jr",
            keep_count: 1,
            keep: [1, 0, 0],
            mem_sp_imm: false,
            mem_reg_imm: false,
        });
    }
    None
}

/// Returns true if a section name is strictly read-only constant data eligible for merging.
/// Never merges `.data`, `.bss`, `.mmio`, or `.volatile` sections (`OPTC-TST-004`).
pub fn is_mergeable_rodata_section(name: &[u8]) -> bool {
    name == b".rodata"
        || name.starts_with(b".rodata.")
        || name == b"\"rodata\""
        || name == b"\".rodata\""
        || name.starts_with(b"\".rodata.")
}

/// Returns true if an assembly data directive holds a pure constant scalar/string payload
/// (never a relocation or capability pointer that could alter provenance!).
pub fn is_const_data_directive(op: &[u8]) -> bool {
    op == b".word"
        || op == b".quad"
        || op == b".half"
        || op == b".byte"
        || op == b".asciz"
        || op == b".ascii"
        || op == b".string"
}
