// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::registers::{A0, RA, T0, T1, T3, TP, ZERO};

pub const LOAD: u32 = 0x03;
pub const OP_IMM: u32 = 0x13;
pub const AUIPC: u32 = 0x17;
pub const STORE: u32 = 0x23;
pub const OP: u32 = 0x33;
pub const LUI: u32 = 0x37;
pub const BRANCH: u32 = 0x63;
pub const JALR: u32 = 0x67;
pub const JAL: u32 = 0x6f;

pub const MASK_OPCODE: u32 = 0x7f;
pub const MASK_RD: u32 = 0xf80;
pub const MASK_FUNCT3: u32 = 0x7000;
pub const MASK_RS1: u32 = 0xf_8000;
pub const MASK_RS2: u32 = 0x1f0_0000;

const fn bits(v: u64, high: u32, low: u32) -> u32 {
    ((v >> low) & ((1u64 << (high - low + 1)) - 1)) as u32
}

const fn bit(v: u64, n: u32) -> u32 {
    ((v >> n) & 1) as u32
}

pub const fn i(v: u64) -> u32 {
    bits(v, 11, 0) << 20
}

pub const fn s(v: u64) -> u32 {
    (bits(v, 11, 5) << 25) | (bits(v, 4, 0) << 7)
}

pub const fn b(v: u64) -> u32 {
    (bit(v, 12) << 31) | (bits(v, 10, 5) << 25) | (bits(v, 4, 1) << 8) | (bit(v, 11) << 7)
}

pub const fn u(hi: u64) -> u32 {
    bits(hi, 19, 0) << 12
}

pub const fn j(v: u64) -> u32 {
    (bit(v, 20) << 31) | (bits(v, 10, 1) << 21) | (bit(v, 11) << 20) | (bits(v, 19, 12) << 12)
}

pub const fn cj(v: u64) -> u32 {
    (bit(v, 11) << 12)
        | (bit(v, 4) << 11)
        | (bits(v, 9, 8) << 9)
        | (bit(v, 10) << 8)
        | (bit(v, 6) << 7)
        | (bit(v, 7) << 6)
        | (bits(v, 3, 1) << 3)
        | (bit(v, 5) << 2)
}

pub const fn cb(v: u64) -> u32 {
    (bit(v, 8) << 12)
        | (bits(v, 4, 3) << 10)
        | (bits(v, 7, 6) << 5)
        | (bits(v, 2, 1) << 3)
        | (bit(v, 5) << 2)
}

pub const fn with_i(insn: u32, v: u64) -> u32 {
    (insn & 0x000f_ffff) | i(v)
}

pub const fn with_s(insn: u32, v: u64) -> u32 {
    (insn & 0x01ff_f07f) | s(v)
}

pub const fn with_b(insn: u32, v: u64) -> u32 {
    (insn & 0x01ff_f07f) | b(v)
}

pub const fn with_u(insn: u32, hi: u64) -> u32 {
    (insn & 0xfff) | u(hi)
}

pub const fn with_j(insn: u32, v: u64) -> u32 {
    (insn & 0xfff) | j(v)
}

pub const fn with_cj(insn: u32, v: u64) -> u32 {
    (insn & 0xe003) | cj(v)
}

pub const fn with_cb(insn: u32, v: u64) -> u32 {
    (insn & 0xe383) | cb(v)
}

pub const fn hi20(v: u64) -> u64 {
    (v.wrapping_add(0x800) >> 12) & 0xf_ffff
}

pub const fn lo12(v: u64) -> i64 {
    ((v & 0xfff) as i64 ^ 0x800) - 0x800
}

pub const fn fits_signed(v: i64, bits: u32) -> bool {
    if bits >= 64 {
        return true;
    }
    let half = 1i64 << (bits - 1);
    v >= -half && v < half
}

pub const fn r_word(opcode: u32, funct3: u32, funct7: u32, rd: u32, rs1: u32, rs2: u32) -> u32 {
    (opcode & 0x7f)
        | ((rd & 31) << 7)
        | ((funct3 & 7) << 12)
        | ((rs1 & 31) << 15)
        | ((rs2 & 31) << 20)
        | ((funct7 & 0x7f) << 25)
}

pub const fn i_word(opcode: u32, funct3: u32, rd: u32, rs1: u32, imm: u64) -> u32 {
    (opcode & 0x7f) | ((rd & 31) << 7) | ((funct3 & 7) << 12) | ((rs1 & 31) << 15) | i(imm)
}

pub const fn s_word(opcode: u32, funct3: u32, rs1: u32, rs2: u32, imm: u64) -> u32 {
    (opcode & 0x7f) | ((funct3 & 7) << 12) | ((rs1 & 31) << 15) | ((rs2 & 31) << 20) | s(imm)
}

pub const fn u_word(opcode: u32, rd: u32, hi: u64) -> u32 {
    (opcode & 0x7f) | ((rd & 31) << 7) | u(hi)
}

const X0: u32 = ZERO as u32;
const XRA: u32 = RA as u32;
const XTP: u32 = TP as u32;
const XT0: u32 = T0 as u32;
const XT1: u32 = T1 as u32;
const XA0: u32 = A0 as u32;
const XT3: u32 = T3 as u32;

pub const NOP: u32 = OP_IMM | (X0 << 7) | (X0 << 15);
pub const C_NOP: u32 = 0b01;
pub const C_J: u32 = (0b101 << 13) | 0b01;
pub const C_JAL: u32 = (0b001 << 13) | 0b01;
pub const ADD_A0_A0_TP: u32 = OP | (XA0 << 7) | (XA0 << 15) | (XTP << 20);
pub const LD_A0_8_A0: u32 = LOAD | (XA0 << 7) | (3 << 12) | (XA0 << 15) | (8 << 20);
pub const LW_A0_4_A0: u32 = LOAD | (XA0 << 7) | (2 << 12) | (XA0 << 15) | (4 << 20);
pub const JR_T0: u32 = JALR | (X0 << 7) | (XT0 << 15);
pub const AUIPC_T3: u32 = AUIPC | (XT3 << 7);
pub const LD_T3_T3: u32 = LOAD | (XT3 << 7) | (3 << 12) | (XT3 << 15);
pub const LW_T3_T3: u32 = LOAD | (XT3 << 7) | (2 << 12) | (XT3 << 15);
pub const JALR_T1_T3: u32 = JALR | (XT1 << 7) | (XT3 << 15);

pub const AUIPC_A0: u32 = AUIPC | (XA0 << 7);
pub const AUIPC_A0_MASK: u32 = MASK_OPCODE | MASK_RD;
pub const ADDI_A0_A0: u32 = OP_IMM | (XA0 << 7) | (XA0 << 15);
pub const NO_IMMEDIATE_MASK: u32 = MASK_OPCODE | MASK_RD | MASK_FUNCT3 | MASK_RS1;
pub const JALR_RA: u32 = JALR | (XRA << 7);
pub const JALR_RA_MASK: u32 = MASK_OPCODE | MASK_RD | MASK_FUNCT3;
pub const LOAD_A0: u32 = LOAD | (XA0 << 15);
pub const LOAD_A0_MASK: u32 = MASK_OPCODE | MASK_RS1;
pub const JALR_T0_T0: u32 = JALR | (XT0 << 7) | (XT0 << 15);
pub const JALR_MASK: u32 = MASK_OPCODE | MASK_FUNCT3;
