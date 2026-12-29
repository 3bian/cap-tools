// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::encoding::fields;

use crate::machine::addresses as address;
use crate::machine::float::FloatFormat;
use crate::machine::float::RoundingMode;
use crate::machine::float_arithmetic;
use crate::machine::processor::DataAccess;
use crate::machine::processor::Processor;
use crate::machine::trap::Trap;
use crate::machine::vector::MAX_VLEN_BYTES;
use crate::machine::vector::VTypeConfig;
use crate::machine::vector::decode_vtype;

#[derive(Clone, Copy, Eq, PartialEq)]
enum FloatBinOp {
    Add,
    Sub,
    Rsub,
    Mul,
    Div,
    Rdiv,
    Min,
    Max,
    Sgnj,
    Sgnjn,
    Sgnjx,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum FloatCmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum FloatCvtOp {
    ToUint,
    ToInt,
    ToUintRtz,
    ToIntRtz,
    FromUint,
    FromInt,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum FloatFmaOp {
    Madd,
    Nmadd,
    Msub,
    Nmsub,
    Macc,
    Nmacc,
    Msac,
    Nmsac,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum FloatRedOp {
    Sum,
    Min,
    Max,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum IntBinOp {
    Add,
    Sub,
    Rsub,
    And,
    Or,
    Xor,
    Sll,
    Srl,
    Sra,
    Mul,
    Mulh,
    Mulhu,
    Mulhsu,
    Divu,
    Div,
    Remu,
    Rem,
    Minu,
    Min,
    Maxu,
    Max,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum IntCmpOp {
    Eq,
    Ne,
    Ltu,
    Lt,
    Leu,
    Le,
    Gtu,
    Gt,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum IntMacOp {
    Madd,
    Nmsub,
    Macc,
    Nmsac,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum IntRedOp {
    Sum,
    And,
    Or,
    Xor,
    Minu,
    Min,
    Maxu,
    Max,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum IntSrc {
    Vv,
    Vx,
    ViSigned,
    ViUnsigned,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum LoadKind {
    Unit(usize, bool),
    Strided(usize),
    Indexed(usize),
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum MaskBinOp {
    Andn,
    And,
    Or,
    Xor,
    Orn,
    Nand,
    Nor,
    Xnor,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum StoreKind {
    Unit(usize),
    Strided(usize),
    Indexed(usize),
}

impl IntBinOp {
    fn apply(self, a: u64, b: u64, sew_bits: u32) -> u64 {
        let mask = sew_mask(sew_bits);
        let ua = a & mask;
        let ub = b & mask;
        let sa = sign_extend_sew(ua, sew_bits);
        let sb = sign_extend_sew(ub, sew_bits);
        let shift = (ub & (u64::from(sew_bits) - 1)) as u32;
        match self {
            IntBinOp::Add => ua.wrapping_add(ub) & mask,
            IntBinOp::Sub => ua.wrapping_sub(ub) & mask,
            IntBinOp::Rsub => ub.wrapping_sub(ua) & mask,
            IntBinOp::And => ua & ub,
            IntBinOp::Or => ua | ub,
            IntBinOp::Xor => ua ^ ub,
            IntBinOp::Sll => ua.wrapping_shl(shift) & mask,
            IntBinOp::Srl => ua >> shift,
            IntBinOp::Sra => (sa >> shift).cast_unsigned() & mask,
            IntBinOp::Mul => ua.wrapping_mul(ub) & mask,
            IntBinOp::Mulh => ((i128::from(sa) * i128::from(sb)) >> sew_bits) as u64 & mask,
            IntBinOp::Mulhu => ((u128::from(ua) * u128::from(ub)) >> sew_bits) as u64 & mask,
            IntBinOp::Mulhsu => ((i128::from(sa) * i128::from(ub)) >> sew_bits) as u64 & mask,
            IntBinOp::Divu => match ua.checked_div(ub) {
                Some(q) => q,
                None => mask,
            },
            IntBinOp::Remu => {
                if ub == 0 {
                    ua
                } else {
                    ua % ub
                }
            }
            IntBinOp::Div => {
                let min = sign_extend_sew(1u64 << (sew_bits - 1), sew_bits);
                if sb == 0 {
                    mask
                } else if sa == min && sb == -1 {
                    min.cast_unsigned() & mask
                } else {
                    (sa / sb).cast_unsigned() & mask
                }
            }
            IntBinOp::Rem => {
                let min = sign_extend_sew(1u64 << (sew_bits - 1), sew_bits);
                if sb == 0 {
                    ua
                } else if sa == min && sb == -1 {
                    0
                } else {
                    (sa % sb).cast_unsigned() & mask
                }
            }
            IntBinOp::Minu => {
                if ua < ub {
                    ua
                } else {
                    ub
                }
            }
            IntBinOp::Maxu => {
                if ua > ub {
                    ua
                } else {
                    ub
                }
            }
            IntBinOp::Min => {
                if sa < sb {
                    ua
                } else {
                    ub
                }
            }
            IntBinOp::Max => {
                if sa > sb {
                    ua
                } else {
                    ub
                }
            }
        }
    }
}

pub fn vadd_vi(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Add, IntSrc::ViSigned)
}

pub fn vadd_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Add, IntSrc::Vv)
}

pub fn vadd_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Add, IntSrc::Vx)
}

pub fn vand_vi(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::And, IntSrc::ViSigned)
}

pub fn vand_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::And, IntSrc::Vv)
}

pub fn vand_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::And, IntSrc::Vx)
}

pub fn vcpop_m(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let _cfg = active_config(processor)?;
    let rd = fields::destination(word);
    let vs2 = fields::source2(word) as usize;
    let unmasked = vm_unmasked(word);
    let vl = processor.hart.csrs.vl as usize;
    let mut count = 0u64;
    let mut i = 0;
    while i < vl {
        if is_active(processor, unmasked, i) && processor.hart.vector_state.read_mask_bit(vs2, i) {
            count += 1;
        }
        i += 1;
    }
    processor.write(rd, count);
    processor.hart.csrs.vstart = 0;
    Ok(())
}

pub fn vdiv_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Div, IntSrc::Vv)
}

pub fn vdiv_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Div, IntSrc::Vx)
}

pub fn vdivu_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Divu, IntSrc::Vv)
}

pub fn vdivu_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Divu, IntSrc::Vx)
}

pub fn vfadd_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_bin(p, w, FloatBinOp::Add, true)
}

pub fn vfadd_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_bin(p, w, FloatBinOp::Add, false)
}

pub fn vfclass_v(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let format = float_format_for_sew(processor, cfg.sew_bits)?;
    let vd = fields::destination(word) as usize;
    let vs2 = fields::source2(word) as usize;
    let unmasked = vm_unmasked(word);
    let vl = processor.hart.csrs.vl as usize;
    let mut i = processor.hart.csrs.vstart as usize;
    while i < vl {
        if is_active(processor, unmasked, i) {
            let a = processor
                .hart
                .vector_state
                .read_element(vs2, cfg.sew_bytes, i);
            let cls = float_arithmetic::classify(a, format);
            processor
                .hart
                .vector_state
                .write_element(vd, cfg.sew_bytes, i, cls);
        }
        i += 1;
    }
    finish_vector(processor);
    Ok(())
}

pub fn vfcvt_f_x_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_cvt(p, w, FloatCvtOp::FromInt)
}

pub fn vfcvt_f_xu_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_cvt(p, w, FloatCvtOp::FromUint)
}

pub fn vfcvt_rtz_x_f_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_cvt(p, w, FloatCvtOp::ToIntRtz)
}

pub fn vfcvt_rtz_xu_f_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_cvt(p, w, FloatCvtOp::ToUintRtz)
}

pub fn vfcvt_x_f_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_cvt(p, w, FloatCvtOp::ToInt)
}

pub fn vfcvt_xu_f_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_cvt(p, w, FloatCvtOp::ToUint)
}

pub fn vfdiv_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_bin(p, w, FloatBinOp::Div, true)
}

pub fn vfdiv_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_bin(p, w, FloatBinOp::Div, false)
}

pub fn vfirst_m(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let _cfg = active_config(processor)?;
    let rd = fields::destination(word);
    let vs2 = fields::source2(word) as usize;
    let unmasked = vm_unmasked(word);
    let vl = processor.hart.csrs.vl as usize;
    let mut found = u64::MAX;
    let mut i = 0;
    while i < vl {
        if is_active(processor, unmasked, i) && processor.hart.vector_state.read_mask_bit(vs2, i) {
            found = i as u64;
            break;
        }
        i += 1;
    }
    processor.write(rd, found);
    processor.hart.csrs.vstart = 0;
    Ok(())
}

pub fn vfmacc_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_fma(p, w, FloatFmaOp::Macc, true)
}

pub fn vfmacc_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_fma(p, w, FloatFmaOp::Macc, false)
}

pub fn vfmadd_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_fma(p, w, FloatFmaOp::Madd, true)
}

pub fn vfmadd_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_fma(p, w, FloatFmaOp::Madd, false)
}

pub fn vfmax_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_bin(p, w, FloatBinOp::Max, true)
}

pub fn vfmax_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_bin(p, w, FloatBinOp::Max, false)
}

pub fn vfmerge_vfm(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let format = float_format_for_sew(processor, cfg.sew_bits)?;
    let vd = fields::destination(word) as usize;
    let vs2 = fields::source2(word) as usize;
    let fs1 = fields::source1(word);
    let scalar = processor.read_float(fs1, format);
    let vl = processor.hart.csrs.vl as usize;
    let mut i = processor.hart.csrs.vstart as usize;
    while i < vl {
        let val = if processor.hart.vector_state.read_mask_bit(0, i) {
            scalar
        } else {
            processor
                .hart
                .vector_state
                .read_element(vs2, cfg.sew_bytes, i)
        };
        processor
            .hart
            .vector_state
            .write_element(vd, cfg.sew_bytes, i, val);
        i += 1;
    }
    finish_vector(processor);
    Ok(())
}

pub fn vfmin_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_bin(p, w, FloatBinOp::Min, true)
}

pub fn vfmin_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_bin(p, w, FloatBinOp::Min, false)
}

pub fn vfmsac_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_fma(p, w, FloatFmaOp::Msac, true)
}

pub fn vfmsac_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_fma(p, w, FloatFmaOp::Msac, false)
}

pub fn vfmsub_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_fma(p, w, FloatFmaOp::Msub, true)
}

pub fn vfmsub_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_fma(p, w, FloatFmaOp::Msub, false)
}

pub fn vfmul_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_bin(p, w, FloatBinOp::Mul, true)
}

pub fn vfmul_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_bin(p, w, FloatBinOp::Mul, false)
}

pub fn vfmv_f_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let format = float_format_for_sew(processor, cfg.sew_bits)?;
    let fd = fields::destination(word);
    let vs2 = fields::source2(word) as usize;
    let val = processor
        .hart
        .vector_state
        .read_element(vs2, cfg.sew_bytes, 0);
    processor.write_float(fd, val, format);
    processor.hart.csrs.vstart = 0;
    Ok(())
}

pub fn vfmv_s_f(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let format = float_format_for_sew(processor, cfg.sew_bits)?;
    let vd = fields::destination(word) as usize;
    let fs1 = fields::source1(word);
    if processor.hart.csrs.vl > 0 {
        let scalar = processor.read_float(fs1, format);
        processor
            .hart
            .vector_state
            .write_element(vd, cfg.sew_bytes, 0, scalar);
    }
    finish_vector(processor);
    Ok(())
}

pub fn vfmv_v_f(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let format = float_format_for_sew(processor, cfg.sew_bits)?;
    let vd = fields::destination(word) as usize;
    let fs1 = fields::source1(word);
    let scalar = processor.read_float(fs1, format);
    let vl = processor.hart.csrs.vl as usize;
    let mut i = processor.hart.csrs.vstart as usize;
    while i < vl {
        processor
            .hart
            .vector_state
            .write_element(vd, cfg.sew_bytes, i, scalar);
        i += 1;
    }
    finish_vector(processor);
    Ok(())
}

pub fn vfnmacc_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_fma(p, w, FloatFmaOp::Nmacc, true)
}

pub fn vfnmacc_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_fma(p, w, FloatFmaOp::Nmacc, false)
}

pub fn vfnmadd_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_fma(p, w, FloatFmaOp::Nmadd, true)
}

pub fn vfnmadd_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_fma(p, w, FloatFmaOp::Nmadd, false)
}

pub fn vfnmsac_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_fma(p, w, FloatFmaOp::Nmsac, true)
}

pub fn vfnmsac_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_fma(p, w, FloatFmaOp::Nmsac, false)
}

pub fn vfnmsub_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_fma(p, w, FloatFmaOp::Nmsub, true)
}

pub fn vfnmsub_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_fma(p, w, FloatFmaOp::Nmsub, false)
}

pub fn vfrdiv_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_bin(p, w, FloatBinOp::Rdiv, true)
}

pub fn vfredmax_vs(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_red(p, w, FloatRedOp::Max)
}

pub fn vfredmin_vs(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_red(p, w, FloatRedOp::Min)
}

pub fn vfredosum_vs(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_red(p, w, FloatRedOp::Sum)
}

pub fn vfredusum_vs(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_red(p, w, FloatRedOp::Sum)
}

pub fn vfrsub_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_bin(p, w, FloatBinOp::Rsub, true)
}

pub fn vfsgnj_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_bin(p, w, FloatBinOp::Sgnj, true)
}

pub fn vfsgnj_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_bin(p, w, FloatBinOp::Sgnj, false)
}

pub fn vfsgnjn_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_bin(p, w, FloatBinOp::Sgnjn, true)
}

pub fn vfsgnjn_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_bin(p, w, FloatBinOp::Sgnjn, false)
}

pub fn vfsgnjx_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_bin(p, w, FloatBinOp::Sgnjx, true)
}

pub fn vfsgnjx_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_bin(p, w, FloatBinOp::Sgnjx, false)
}

pub fn vfsqrt_v(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let format = float_format_for_sew(processor, cfg.sew_bits)?;
    let mode = float_rounding_mode(processor)?;
    let vd = fields::destination(word) as usize;
    let vs2 = fields::source2(word) as usize;
    let unmasked = vm_unmasked(word);
    let vl = processor.hart.csrs.vl as usize;
    let mut accrued = 0u64;
    let mut i = processor.hart.csrs.vstart as usize;
    while i < vl {
        if is_active(processor, unmasked, i) {
            let a = processor
                .hart
                .vector_state
                .read_element(vs2, cfg.sew_bytes, i);
            let (res, flags) = float_arithmetic::square_root(a, format, mode);
            accrued |= flags;
            processor
                .hart
                .vector_state
                .write_element(vd, cfg.sew_bytes, i, res);
        }
        i += 1;
    }
    if accrued != 0 {
        processor.accrue(accrued);
    }
    finish_vector(processor);
    Ok(())
}

pub fn vfsub_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_bin(p, w, FloatBinOp::Sub, true)
}

pub fn vfsub_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_bin(p, w, FloatBinOp::Sub, false)
}

pub fn vid_v(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let vd = fields::destination(word) as usize;
    let unmasked = vm_unmasked(word);
    let vl = processor.hart.csrs.vl as usize;
    let mask = sew_mask(cfg.sew_bits);
    let mut i = processor.hart.csrs.vstart as usize;
    while i < vl {
        if is_active(processor, unmasked, i) {
            processor
                .hart
                .vector_state
                .write_element(vd, cfg.sew_bytes, i, (i as u64) & mask);
        }
        i += 1;
    }
    finish_vector(processor);
    Ok(())
}

pub fn vl1re16_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_load(p, w, 1, 2)
}

pub fn vl1re32_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_load(p, w, 1, 4)
}

pub fn vl1re64_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_load(p, w, 1, 8)
}

pub fn vl1re8_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_load(p, w, 1, 1)
}

pub fn vl2re16_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_load(p, w, 2, 2)
}

pub fn vl2re32_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_load(p, w, 2, 4)
}

pub fn vl2re64_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_load(p, w, 2, 8)
}

pub fn vl2re8_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_load(p, w, 2, 1)
}

pub fn vl4re16_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_load(p, w, 4, 2)
}

pub fn vl4re32_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_load(p, w, 4, 4)
}

pub fn vl4re64_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_load(p, w, 4, 8)
}

pub fn vl4re8_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_load(p, w, 4, 1)
}

pub fn vl8re16_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_load(p, w, 8, 2)
}

pub fn vl8re32_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_load(p, w, 8, 4)
}

pub fn vl8re64_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_load(p, w, 8, 8)
}

pub fn vl8re8_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_load(p, w, 8, 1)
}

pub fn vle16_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_load(p, w, LoadKind::Unit(2, false))
}

pub fn vle16ff_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_load(p, w, LoadKind::Unit(2, true))
}

pub fn vle32_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_load(p, w, LoadKind::Unit(4, false))
}

pub fn vle32ff_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_load(p, w, LoadKind::Unit(4, true))
}

pub fn vle64_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_load(p, w, LoadKind::Unit(8, false))
}

pub fn vle64ff_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_load(p, w, LoadKind::Unit(8, true))
}

pub fn vle8_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_load(p, w, LoadKind::Unit(1, false))
}

pub fn vle8ff_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_load(p, w, LoadKind::Unit(1, true))
}

#[inline(never)]
pub fn vlm_v(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_vector()?;
    let vd = fields::destination(word) as usize;
    let rs1 = fields::source1(word);
    let evl = (processor.hart.csrs.vl as usize).div_ceil(8);
    let vstart = processor.hart.csrs.vstart as usize;
    let mut i = vstart;
    while i < evl {
        let addr = match processor.data_address(rs1, i as u64, 1, DataAccess::Load) {
            Ok(addr) => addr,
            Err(trap) => {
                processor.hart.csrs.vstart = i as u64;
                return Err(trap);
            }
        };
        let byte = match processor.load(addr, 1) {
            Ok(v) => v as u8,
            Err(trap) => {
                processor.hart.csrs.vstart = i as u64;
                return Err(trap);
            }
        };
        if i < MAX_VLEN_BYTES {
            processor.hart.vector_state.regs[vd & 31][i] = byte;
        }
        i += 1;
    }
    finish_vector(processor);
    Ok(())
}

pub fn vloxei16_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_load(p, w, LoadKind::Indexed(2))
}

pub fn vloxei32_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_load(p, w, LoadKind::Indexed(4))
}

pub fn vloxei64_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_load(p, w, LoadKind::Indexed(8))
}

pub fn vloxei8_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_load(p, w, LoadKind::Indexed(1))
}

pub fn vlse16_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_load(p, w, LoadKind::Strided(2))
}

pub fn vlse32_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_load(p, w, LoadKind::Strided(4))
}

pub fn vlse64_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_load(p, w, LoadKind::Strided(8))
}

pub fn vlse8_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_load(p, w, LoadKind::Strided(1))
}

pub fn vluxei16_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_load(p, w, LoadKind::Indexed(2))
}

pub fn vluxei32_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_load(p, w, LoadKind::Indexed(4))
}

pub fn vluxei64_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_load(p, w, LoadKind::Indexed(8))
}

pub fn vluxei8_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_load(p, w, LoadKind::Indexed(1))
}

pub fn vmacc_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_mac(p, w, IntMacOp::Macc, false)
}

pub fn vmacc_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_mac(p, w, IntMacOp::Macc, true)
}

pub fn vmadd_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_mac(p, w, IntMacOp::Madd, false)
}

pub fn vmadd_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_mac(p, w, IntMacOp::Madd, true)
}

pub fn vmand_mm(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    mask_bin(p, w, MaskBinOp::And)
}

pub fn vmandn_mm(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    mask_bin(p, w, MaskBinOp::Andn)
}

pub fn vmax_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Max, IntSrc::Vv)
}

pub fn vmax_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Max, IntSrc::Vx)
}

pub fn vmaxu_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Maxu, IntSrc::Vv)
}

pub fn vmaxu_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Maxu, IntSrc::Vx)
}

pub fn vmerge_vim(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_merge(p, w, IntSrc::ViSigned)
}

pub fn vmerge_vvm(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_merge(p, w, IntSrc::Vv)
}

pub fn vmerge_vxm(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_merge(p, w, IntSrc::Vx)
}

pub fn vmfeq_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_cmp(p, w, FloatCmpOp::Eq, true)
}

pub fn vmfeq_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_cmp(p, w, FloatCmpOp::Eq, false)
}

pub fn vmfge_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_cmp(p, w, FloatCmpOp::Ge, true)
}

pub fn vmfgt_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_cmp(p, w, FloatCmpOp::Gt, true)
}

pub fn vmfle_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_cmp(p, w, FloatCmpOp::Le, true)
}

pub fn vmfle_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_cmp(p, w, FloatCmpOp::Le, false)
}

pub fn vmflt_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_cmp(p, w, FloatCmpOp::Lt, true)
}

pub fn vmflt_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_cmp(p, w, FloatCmpOp::Lt, false)
}

pub fn vmfne_vf(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_cmp(p, w, FloatCmpOp::Ne, true)
}

pub fn vmfne_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    float_cmp(p, w, FloatCmpOp::Ne, false)
}

pub fn vmin_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Min, IntSrc::Vv)
}

pub fn vmin_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Min, IntSrc::Vx)
}

pub fn vminu_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Minu, IntSrc::Vv)
}

pub fn vminu_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Minu, IntSrc::Vx)
}

pub fn vmnand_mm(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    mask_bin(p, w, MaskBinOp::Nand)
}

pub fn vmnor_mm(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    mask_bin(p, w, MaskBinOp::Nor)
}

pub fn vmor_mm(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    mask_bin(p, w, MaskBinOp::Or)
}

pub fn vmorn_mm(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    mask_bin(p, w, MaskBinOp::Orn)
}

pub fn vmseq_vi(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_cmp(p, w, IntCmpOp::Eq, IntSrc::ViSigned)
}

pub fn vmseq_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_cmp(p, w, IntCmpOp::Eq, IntSrc::Vv)
}

pub fn vmseq_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_cmp(p, w, IntCmpOp::Eq, IntSrc::Vx)
}

pub fn vmsgt_vi(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_cmp(p, w, IntCmpOp::Gt, IntSrc::ViSigned)
}

pub fn vmsgt_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_cmp(p, w, IntCmpOp::Gt, IntSrc::Vx)
}

pub fn vmsgtu_vi(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_cmp(p, w, IntCmpOp::Gtu, IntSrc::ViSigned)
}

pub fn vmsgtu_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_cmp(p, w, IntCmpOp::Gtu, IntSrc::Vx)
}

pub fn vmsle_vi(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_cmp(p, w, IntCmpOp::Le, IntSrc::ViSigned)
}

pub fn vmsle_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_cmp(p, w, IntCmpOp::Le, IntSrc::Vv)
}

pub fn vmsle_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_cmp(p, w, IntCmpOp::Le, IntSrc::Vx)
}

pub fn vmsleu_vi(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_cmp(p, w, IntCmpOp::Leu, IntSrc::ViSigned)
}

pub fn vmsleu_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_cmp(p, w, IntCmpOp::Leu, IntSrc::Vv)
}

pub fn vmsleu_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_cmp(p, w, IntCmpOp::Leu, IntSrc::Vx)
}

pub fn vmslt_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_cmp(p, w, IntCmpOp::Lt, IntSrc::Vv)
}

pub fn vmslt_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_cmp(p, w, IntCmpOp::Lt, IntSrc::Vx)
}

pub fn vmsltu_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_cmp(p, w, IntCmpOp::Ltu, IntSrc::Vv)
}

pub fn vmsltu_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_cmp(p, w, IntCmpOp::Ltu, IntSrc::Vx)
}

pub fn vmsne_vi(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_cmp(p, w, IntCmpOp::Ne, IntSrc::ViSigned)
}

pub fn vmsne_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_cmp(p, w, IntCmpOp::Ne, IntSrc::Vv)
}

pub fn vmsne_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_cmp(p, w, IntCmpOp::Ne, IntSrc::Vx)
}

pub fn vmul_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Mul, IntSrc::Vv)
}

pub fn vmul_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Mul, IntSrc::Vx)
}

pub fn vmulh_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Mulh, IntSrc::Vv)
}

pub fn vmulh_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Mulh, IntSrc::Vx)
}

pub fn vmulhsu_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Mulhsu, IntSrc::Vv)
}

pub fn vmulhsu_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Mulhsu, IntSrc::Vx)
}

pub fn vmulhu_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Mulhu, IntSrc::Vv)
}

pub fn vmulhu_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Mulhu, IntSrc::Vx)
}

pub fn vmv1r_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_move(p, w, 1)
}

pub fn vmv2r_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_move(p, w, 2)
}

pub fn vmv4r_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_move(p, w, 4)
}

pub fn vmv8r_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_move(p, w, 8)
}

pub fn vmv_s_x(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let vd = fields::destination(word) as usize;
    let rs1 = fields::source1(word);
    if processor.hart.csrs.vl > 0 {
        let val = processor.read(rs1) & sew_mask(cfg.sew_bits);
        processor
            .hart
            .vector_state
            .write_element(vd, cfg.sew_bytes, 0, val);
    }
    finish_vector(processor);
    Ok(())
}

pub fn vmv_v_i(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_move(p, w, IntSrc::ViSigned)
}

pub fn vmv_v_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_move(p, w, IntSrc::Vv)
}

pub fn vmv_v_x(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_move(p, w, IntSrc::Vx)
}

pub fn vmv_x_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let rd = fields::destination(word);
    let vs2 = fields::source2(word) as usize;
    let raw = processor
        .hart
        .vector_state
        .read_element(vs2, cfg.sew_bytes, 0);
    let extended = sign_extend_sew(raw, cfg.sew_bits).cast_unsigned();
    processor.write(rd, extended);
    processor.hart.csrs.vstart = 0;
    Ok(())
}

pub fn vmxnor_mm(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    mask_bin(p, w, MaskBinOp::Xnor)
}

pub fn vmxor_mm(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    mask_bin(p, w, MaskBinOp::Xor)
}

pub fn vnmsac_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_mac(p, w, IntMacOp::Nmsac, false)
}

pub fn vnmsac_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_mac(p, w, IntMacOp::Nmsac, true)
}

pub fn vnmsub_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_mac(p, w, IntMacOp::Nmsub, false)
}

pub fn vnmsub_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_mac(p, w, IntMacOp::Nmsub, true)
}

pub fn vor_vi(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Or, IntSrc::ViSigned)
}

pub fn vor_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Or, IntSrc::Vv)
}

pub fn vor_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Or, IntSrc::Vx)
}

pub fn vredand_vs(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_red(p, w, IntRedOp::And)
}

pub fn vredmax_vs(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_red(p, w, IntRedOp::Max)
}

pub fn vredmaxu_vs(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_red(p, w, IntRedOp::Maxu)
}

pub fn vredmin_vs(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_red(p, w, IntRedOp::Min)
}

pub fn vredminu_vs(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_red(p, w, IntRedOp::Minu)
}

pub fn vredor_vs(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_red(p, w, IntRedOp::Or)
}

pub fn vredsum_vs(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_red(p, w, IntRedOp::Sum)
}

pub fn vredxor_vs(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_red(p, w, IntRedOp::Xor)
}

pub fn vrem_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Rem, IntSrc::Vv)
}

pub fn vrem_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Rem, IntSrc::Vx)
}

pub fn vremu_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Remu, IntSrc::Vv)
}

pub fn vremu_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Remu, IntSrc::Vx)
}

pub fn vrsub_vi(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Rsub, IntSrc::ViSigned)
}

pub fn vrsub_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Rsub, IntSrc::Vx)
}

pub fn vs1r_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_store(p, w, 1)
}

pub fn vs2r_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_store(p, w, 2)
}

pub fn vs4r_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_store(p, w, 4)
}

pub fn vs8r_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    whole_store(p, w, 8)
}

pub fn vse16_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_store(p, w, StoreKind::Unit(2))
}

pub fn vse32_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_store(p, w, StoreKind::Unit(4))
}

pub fn vse64_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_store(p, w, StoreKind::Unit(8))
}

pub fn vse8_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_store(p, w, StoreKind::Unit(1))
}

#[inline(never)]
pub fn vsetivli(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let rd = fields::destination(word);
    let uimm5 = u64::from((word >> 15) & 31);
    let zimm10 = u64::from((word >> 20) & 0x3ff);
    apply_vset(processor, rd, Some(uimm5), 0, zimm10)
}

#[inline(never)]
pub fn vsetvl(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let rd = fields::destination(word);
    let rs1 = fields::source1(word);
    let rs2 = fields::source2(word);
    let xlen = processor.hart.xlen;
    let new_vtype = xlen.unsigned(processor.read(rs2));
    apply_vset(processor, rd, None, rs1, new_vtype)
}

#[inline(never)]
pub fn vsetvli(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let rd = fields::destination(word);
    let rs1 = fields::source1(word);
    let zimm11 = u64::from((word >> 20) & 0x7ff);
    apply_vset(processor, rd, None, rs1, zimm11)
}

pub fn vsext_vf2(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_ext(p, w, 2, true)
}

pub fn vsext_vf4(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_ext(p, w, 4, true)
}

pub fn vsext_vf8(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_ext(p, w, 8, true)
}

pub fn vslide1down_vx(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let vd = fields::destination(word) as usize;
    let vs2 = fields::source2(word) as usize;
    let rs1 = fields::source1(word);
    let unmasked = vm_unmasked(word);
    let vl = processor.hart.csrs.vl as usize;
    let scalar = processor.read(rs1) & sew_mask(cfg.sew_bits);
    let mut i = processor.hart.csrs.vstart as usize;
    while i < vl {
        if is_active(processor, unmasked, i) {
            let val = if i + 1 == vl {
                scalar
            } else {
                processor
                    .hart
                    .vector_state
                    .read_element(vs2, cfg.sew_bytes, i + 1)
            };
            processor
                .hart
                .vector_state
                .write_element(vd, cfg.sew_bytes, i, val);
        }
        i += 1;
    }
    finish_vector(processor);
    Ok(())
}

pub fn vslide1up_vx(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let vd = fields::destination(word) as usize;
    let vs2 = fields::source2(word) as usize;
    let rs1 = fields::source1(word);
    let unmasked = vm_unmasked(word);
    let vl = processor.hart.csrs.vl as usize;
    let vstart = processor.hart.csrs.vstart as usize;
    let scalar = processor.read(rs1) & sew_mask(cfg.sew_bits);
    let mut i = vl;
    while i > vstart {
        i -= 1;
        if is_active(processor, unmasked, i) {
            let val = if i == 0 {
                scalar
            } else {
                processor
                    .hart
                    .vector_state
                    .read_element(vs2, cfg.sew_bytes, i - 1)
            };
            processor
                .hart
                .vector_state
                .write_element(vd, cfg.sew_bytes, i, val);
        }
    }
    finish_vector(processor);
    Ok(())
}

pub fn vslidedown_vi(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    slide_down(p, w, zimm5(w))
}

pub fn vslidedown_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    let xlen = p.hart.xlen;
    let off = xlen.unsigned(p.read(fields::source1(w)));
    slide_down(p, w, off)
}

pub fn vslideup_vi(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    slide_up(p, w, zimm5(w))
}

pub fn vslideup_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    let xlen = p.hart.xlen;
    let off = xlen.unsigned(p.read(fields::source1(w)));
    slide_up(p, w, off)
}

pub fn vsll_vi(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Sll, IntSrc::ViUnsigned)
}

pub fn vsll_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Sll, IntSrc::Vv)
}

pub fn vsll_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Sll, IntSrc::Vx)
}

#[inline(never)]
pub fn vsm_v(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_vector()?;
    let vs3 = fields::destination(word) as usize;
    let rs1 = fields::source1(word);
    let evl = (processor.hart.csrs.vl as usize).div_ceil(8);
    let vstart = processor.hart.csrs.vstart as usize;
    let mut i = vstart;
    while i < evl {
        let addr = match processor.data_address(rs1, i as u64, 1, DataAccess::Store) {
            Ok(addr) => addr,
            Err(trap) => {
                processor.hart.csrs.vstart = i as u64;
                return Err(trap);
            }
        };
        let byte = if i < MAX_VLEN_BYTES {
            processor.hart.vector_state.regs[vs3 & 31][i]
        } else {
            0
        };
        if let Err(trap) = processor.store(addr, 1, u64::from(byte)) {
            processor.hart.csrs.vstart = i as u64;
            return Err(trap);
        }
        i += 1;
    }
    finish_vector(processor);
    Ok(())
}

pub fn vsoxei16_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_store(p, w, StoreKind::Indexed(2))
}

pub fn vsoxei32_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_store(p, w, StoreKind::Indexed(4))
}

pub fn vsoxei64_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_store(p, w, StoreKind::Indexed(8))
}

pub fn vsoxei8_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_store(p, w, StoreKind::Indexed(1))
}

pub fn vsra_vi(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Sra, IntSrc::ViUnsigned)
}

pub fn vsra_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Sra, IntSrc::Vv)
}

pub fn vsra_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Sra, IntSrc::Vx)
}

pub fn vsrl_vi(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Srl, IntSrc::ViUnsigned)
}

pub fn vsrl_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Srl, IntSrc::Vv)
}

pub fn vsrl_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Srl, IntSrc::Vx)
}

pub fn vsse16_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_store(p, w, StoreKind::Strided(2))
}

pub fn vsse32_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_store(p, w, StoreKind::Strided(4))
}

pub fn vsse64_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_store(p, w, StoreKind::Strided(8))
}

pub fn vsse8_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_store(p, w, StoreKind::Strided(1))
}

pub fn vsub_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Sub, IntSrc::Vv)
}

pub fn vsub_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Sub, IntSrc::Vx)
}

pub fn vsuxei16_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_store(p, w, StoreKind::Indexed(2))
}

pub fn vsuxei32_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_store(p, w, StoreKind::Indexed(4))
}

pub fn vsuxei64_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_store(p, w, StoreKind::Indexed(8))
}

pub fn vsuxei8_v(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    vector_store(p, w, StoreKind::Indexed(1))
}

pub fn vxor_vi(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Xor, IntSrc::ViSigned)
}

pub fn vxor_vv(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Xor, IntSrc::Vv)
}

pub fn vxor_vx(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_bin(p, w, IntBinOp::Xor, IntSrc::Vx)
}

pub fn vzext_vf2(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_ext(p, w, 2, false)
}

pub fn vzext_vf4(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_ext(p, w, 4, false)
}

pub fn vzext_vf8(p: &mut Processor<'_>, w: u32) -> Result<(), Trap> {
    int_ext(p, w, 8, false)
}

fn active_config(processor: &Processor<'_>) -> Result<VTypeConfig, Trap> {
    processor.check_vector()?;
    let xlen_bits = processor.hart.xlen.bits();
    let vlen = processor.hart.vector_state.vlen;
    match decode_vtype(processor.hart.csrs.vtype, vlen, xlen_bits) {
        Some(cfg) => Ok(cfg),
        None => Err(processor.illegal()),
    }
}

fn apply_vset(
    processor: &mut Processor<'_>,
    rd: u32,
    avl_from_imm: Option<u64>,
    rs1: u32,
    new_vtype: u64,
) -> Result<(), Trap> {
    processor.check_vector()?;
    let xlen = processor.hart.xlen;
    let xlen_bits = xlen.bits();
    let vill = 1u64 << (xlen_bits - 1);
    let vlen = processor.hart.vector_state.vlen;
    let old_cfg = decode_vtype(processor.hart.csrs.vtype, vlen, xlen_bits);
    let old_vl = processor.hart.csrs.vl;

    let (final_vtype, final_vl) = match decode_vtype(new_vtype, vlen, xlen_bits) {
        None => (vill, 0u64),
        Some(cfg) => {
            let vlmax = cfg.vlmax;
            let vl = match avl_from_imm {
                Some(imm) => {
                    if imm <= vlmax {
                        imm
                    } else {
                        vlmax
                    }
                }
                None => {
                    if rs1 != 0 {
                        let avl = xlen.unsigned(processor.read(rs1));
                        if avl <= vlmax { avl } else { vlmax }
                    } else if rd != 0 {
                        vlmax
                    } else {
                        match old_cfg {
                            Some(prev) if prev.vlmax == vlmax => {
                                if old_vl <= vlmax {
                                    old_vl
                                } else {
                                    vlmax
                                }
                            }
                            _ => {
                                processor.hart.csrs.vtype = vill;
                                processor.hart.csrs.vl = 0;
                                processor.hart.csrs.vstart = 0;
                                processor.mark_vector_dirty();
                                processor.record.csr_writes.push((address::VTYPE, vill));
                                processor.record.csr_writes.push((address::VL, 0));
                                processor.write(rd, 0);
                                return Ok(());
                            }
                        }
                    }
                }
            };
            (new_vtype, vl)
        }
    };

    processor.hart.csrs.vtype = final_vtype;
    processor.hart.csrs.vl = final_vl;
    processor.hart.csrs.vstart = 0;
    processor.mark_vector_dirty();
    processor
        .record
        .csr_writes
        .push((address::VTYPE, final_vtype));
    processor.record.csr_writes.push((address::VL, final_vl));
    processor.write(rd, final_vl);
    Ok(())
}

fn eew_emul_regs(cfg: &VTypeConfig, eew_bytes: usize) -> usize {
    let numerator = cfg.emul_regs * eew_bytes;
    let regs = numerator / cfg.sew_bytes;
    if regs < 1 { 1 } else { regs }
}

fn finish_vector(processor: &mut Processor<'_>) {
    processor.hart.csrs.vstart = 0;
    processor.mark_vector_dirty();
}

fn float_bin(
    processor: &mut Processor<'_>,
    word: u32,
    op: FloatBinOp,
    is_vf: bool,
) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let format = float_format_for_sew(processor, cfg.sew_bits)?;
    let mode = float_rounding_mode(processor)?;
    let vd = fields::destination(word) as usize;
    let vs2 = fields::source2(word) as usize;
    let src1 = fields::source1(word);
    let unmasked = vm_unmasked(word);
    let scalar = if is_vf {
        processor.read_float(src1, format)
    } else {
        0
    };
    let sign_bit = format.sign(true);
    let vl = processor.hart.csrs.vl as usize;
    let mut accrued = 0u64;
    let mut i = processor.hart.csrs.vstart as usize;
    while i < vl {
        if is_active(processor, unmasked, i) {
            let a = processor
                .hart
                .vector_state
                .read_element(vs2, cfg.sew_bytes, i);
            let b = if is_vf {
                scalar
            } else {
                processor
                    .hart
                    .vector_state
                    .read_element(src1 as usize, cfg.sew_bytes, i)
            };
            let (res, flags) = match op {
                FloatBinOp::Add => float_arithmetic::add(a, b, format, mode),
                FloatBinOp::Sub => float_arithmetic::subtract(a, b, format, mode),
                FloatBinOp::Rsub => float_arithmetic::subtract(b, a, format, mode),
                FloatBinOp::Mul => float_arithmetic::multiply(a, b, format, mode),
                FloatBinOp::Div => float_arithmetic::divide(a, b, format, mode),
                FloatBinOp::Rdiv => float_arithmetic::divide(b, a, format, mode),
                FloatBinOp::Min => float_arithmetic::minimum(a, b, format),
                FloatBinOp::Max => float_arithmetic::maximum(a, b, format),
                FloatBinOp::Sgnj => ((a & !sign_bit) | (b & sign_bit), 0),
                FloatBinOp::Sgnjn => ((a & !sign_bit) | ((!b) & sign_bit), 0),
                FloatBinOp::Sgnjx => (a ^ (b & sign_bit), 0),
            };
            accrued |= flags;
            processor
                .hart
                .vector_state
                .write_element(vd, cfg.sew_bytes, i, res);
        }
        i += 1;
    }
    if accrued != 0 {
        processor.accrue(accrued);
    }
    finish_vector(processor);
    Ok(())
}

fn float_cmp(
    processor: &mut Processor<'_>,
    word: u32,
    op: FloatCmpOp,
    is_vf: bool,
) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let format = float_format_for_sew(processor, cfg.sew_bits)?;
    let vd = fields::destination(word) as usize;
    let vs2 = fields::source2(word) as usize;
    let src1 = fields::source1(word);
    let unmasked = vm_unmasked(word);
    let scalar = if is_vf {
        processor.read_float(src1, format)
    } else {
        0
    };
    let vl = processor.hart.csrs.vl as usize;
    let vstart = processor.hart.csrs.vstart as usize;
    let mut results = [0u8; MAX_VLEN_BYTES];
    let mut written = [0u8; MAX_VLEN_BYTES];
    let mut accrued = 0u64;
    let mut i = vstart;
    while i < vl {
        if is_active(processor, unmasked, i) {
            let a = processor
                .hart
                .vector_state
                .read_element(vs2, cfg.sew_bytes, i);
            let b = if is_vf {
                scalar
            } else {
                processor
                    .hart
                    .vector_state
                    .read_element(src1 as usize, cfg.sew_bytes, i)
            };
            let (cond, flags) = match op {
                FloatCmpOp::Eq => {
                    let (r, f) = float_arithmetic::equal(a, b, format);
                    (r != 0, f)
                }
                FloatCmpOp::Ne => {
                    let (r, f) = float_arithmetic::equal(a, b, format);
                    (r == 0, f)
                }
                FloatCmpOp::Lt => {
                    let (r, f) = float_arithmetic::less(a, b, format);
                    (r != 0, f)
                }
                FloatCmpOp::Le => {
                    let (r, f) = float_arithmetic::less_or_equal(a, b, format);
                    (r != 0, f)
                }
                FloatCmpOp::Gt => {
                    let (r, f) = float_arithmetic::less(b, a, format);
                    (r != 0, f)
                }
                FloatCmpOp::Ge => {
                    let (r, f) = float_arithmetic::less_or_equal(b, a, format);
                    (r != 0, f)
                }
            };
            accrued |= flags;
            let byte = i / 8;
            let bit = 1u8 << (i % 8);
            if byte < MAX_VLEN_BYTES {
                written[byte] |= bit;
                if cond {
                    results[byte] |= bit;
                }
            }
        }
        i += 1;
    }
    let mut b = 0;
    let vlenb = processor.hart.vector_state.vlen_bytes();
    while b < vlenb {
        if written[b] != 0 {
            let old = processor.hart.vector_state.regs[vd & 31][b];
            processor.hart.vector_state.regs[vd & 31][b] = (old & !written[b]) | results[b];
        }
        b += 1;
    }
    if accrued != 0 {
        processor.accrue(accrued);
    }
    finish_vector(processor);
    Ok(())
}

fn float_cvt(processor: &mut Processor<'_>, word: u32, op: FloatCvtOp) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let format = float_format_for_sew(processor, cfg.sew_bits)?;
    let mode = float_rounding_mode(processor)?;
    let vd = fields::destination(word) as usize;
    let vs2 = fields::source2(word) as usize;
    let unmasked = vm_unmasked(word);
    let vl = processor.hart.csrs.vl as usize;
    let mask = sew_mask(cfg.sew_bits);
    let mut accrued = 0u64;
    let mut i = processor.hart.csrs.vstart as usize;
    while i < vl {
        if is_active(processor, unmasked, i) {
            let a = processor
                .hart
                .vector_state
                .read_element(vs2, cfg.sew_bytes, i);
            let (res, flags) = match op {
                FloatCvtOp::ToUint => {
                    float_arithmetic::to_integer(a, format, mode, false, cfg.sew_bits)
                }
                FloatCvtOp::ToInt => {
                    float_arithmetic::to_integer(a, format, mode, true, cfg.sew_bits)
                }
                FloatCvtOp::ToUintRtz => float_arithmetic::to_integer(
                    a,
                    format,
                    RoundingMode::TowardZero,
                    false,
                    cfg.sew_bits,
                ),
                FloatCvtOp::ToIntRtz => float_arithmetic::to_integer(
                    a,
                    format,
                    RoundingMode::TowardZero,
                    true,
                    cfg.sew_bits,
                ),
                FloatCvtOp::FromUint => {
                    float_arithmetic::from_integer(a, false, cfg.sew_bits, format, mode)
                }
                FloatCvtOp::FromInt => {
                    float_arithmetic::from_integer(a, true, cfg.sew_bits, format, mode)
                }
            };
            accrued |= flags;
            processor
                .hart
                .vector_state
                .write_element(vd, cfg.sew_bytes, i, res & mask);
        }
        i += 1;
    }
    if accrued != 0 {
        processor.accrue(accrued);
    }
    finish_vector(processor);
    Ok(())
}

fn float_fma(
    processor: &mut Processor<'_>,
    word: u32,
    op: FloatFmaOp,
    is_vf: bool,
) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let format = float_format_for_sew(processor, cfg.sew_bits)?;
    let mode = float_rounding_mode(processor)?;
    let vd = fields::destination(word) as usize;
    let vs2 = fields::source2(word) as usize;
    let src1 = fields::source1(word);
    let unmasked = vm_unmasked(word);
    let scalar = if is_vf {
        processor.read_float(src1, format)
    } else {
        0
    };
    let sign = format.sign(true);
    let vl = processor.hart.csrs.vl as usize;
    let mut accrued = 0u64;
    let mut i = processor.hart.csrs.vstart as usize;
    while i < vl {
        if is_active(processor, unmasked, i) {
            let v2 = processor
                .hart
                .vector_state
                .read_element(vs2, cfg.sew_bytes, i);
            let f1 = if is_vf {
                scalar
            } else {
                processor
                    .hart
                    .vector_state
                    .read_element(src1 as usize, cfg.sew_bytes, i)
            };
            let acc = processor
                .hart
                .vector_state
                .read_element(vd, cfg.sew_bytes, i);
            let (res, flags) = match op {
                FloatFmaOp::Madd => float_arithmetic::multiply_add(f1, acc, v2, format, mode),
                FloatFmaOp::Nmadd => {
                    float_arithmetic::multiply_add(f1 ^ sign, acc, v2 ^ sign, format, mode)
                }
                FloatFmaOp::Msub => {
                    float_arithmetic::multiply_add(f1, acc, v2 ^ sign, format, mode)
                }
                FloatFmaOp::Nmsub => {
                    float_arithmetic::multiply_add(f1 ^ sign, acc, v2, format, mode)
                }
                FloatFmaOp::Macc => float_arithmetic::multiply_add(f1, v2, acc, format, mode),
                FloatFmaOp::Nmacc => {
                    float_arithmetic::multiply_add(f1 ^ sign, v2, acc ^ sign, format, mode)
                }
                FloatFmaOp::Msac => {
                    float_arithmetic::multiply_add(f1, v2, acc ^ sign, format, mode)
                }
                FloatFmaOp::Nmsac => {
                    float_arithmetic::multiply_add(f1 ^ sign, v2, acc, format, mode)
                }
            };
            accrued |= flags;
            processor
                .hart
                .vector_state
                .write_element(vd, cfg.sew_bytes, i, res);
        }
        i += 1;
    }
    if accrued != 0 {
        processor.accrue(accrued);
    }
    finish_vector(processor);
    Ok(())
}

fn float_format_for_sew(processor: &Processor<'_>, sew_bits: u32) -> Result<FloatFormat, Trap> {
    if processor.hart.float_format.is_none() && !processor.hart.integer_floats {
        return Err(processor.illegal());
    }
    match sew_bits {
        16 => Ok(FloatFormat::Half),
        32 => Ok(FloatFormat::Single),
        64 => Ok(FloatFormat::Double),
        _ => Err(processor.illegal()),
    }
}

fn float_red(processor: &mut Processor<'_>, word: u32, op: FloatRedOp) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let format = float_format_for_sew(processor, cfg.sew_bits)?;
    let mode = float_rounding_mode(processor)?;
    let vd = fields::destination(word) as usize;
    let vs2 = fields::source2(word) as usize;
    let vs1 = fields::source1(word) as usize;
    let unmasked = vm_unmasked(word);
    let vl = processor.hart.csrs.vl as usize;
    let mut accrued = 0u64;
    if vl > 0 {
        let mut acc = processor
            .hart
            .vector_state
            .read_element(vs1, cfg.sew_bytes, 0);
        let mut i = processor.hart.csrs.vstart as usize;
        while i < vl {
            if is_active(processor, unmasked, i) {
                let elem = processor
                    .hart
                    .vector_state
                    .read_element(vs2, cfg.sew_bytes, i);
                let (next, flags) = match op {
                    FloatRedOp::Sum => float_arithmetic::add(acc, elem, format, mode),
                    FloatRedOp::Min => float_arithmetic::minimum(acc, elem, format),
                    FloatRedOp::Max => float_arithmetic::maximum(acc, elem, format),
                };
                acc = next;
                accrued |= flags;
            }
            i += 1;
        }
        processor
            .hart
            .vector_state
            .write_element(vd, cfg.sew_bytes, 0, acc);
    }
    if accrued != 0 {
        processor.accrue(accrued);
    }
    finish_vector(processor);
    Ok(())
}

fn float_rounding_mode(processor: &Processor<'_>) -> Result<RoundingMode, Trap> {
    match RoundingMode::from_bits(processor.hart.csrs.rounding_mode()) {
        Some(mode) => Ok(mode),
        None => Err(processor.illegal()),
    }
}

fn int_bin(
    processor: &mut Processor<'_>,
    word: u32,
    op: IntBinOp,
    src: IntSrc,
) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let vd = fields::destination(word) as usize;
    let vs2 = fields::source2(word) as usize;
    let src1 = fields::source1(word);
    let unmasked = vm_unmasked(word);
    let scalar = match src {
        IntSrc::Vx => processor.read(src1),
        IntSrc::ViSigned => simm5(word),
        IntSrc::ViUnsigned => zimm5(word),
        IntSrc::Vv => 0,
    };
    let vl = processor.hart.csrs.vl as usize;
    let mut i = processor.hart.csrs.vstart as usize;
    while i < vl {
        if is_active(processor, unmasked, i) {
            let a = processor
                .hart
                .vector_state
                .read_element(vs2, cfg.sew_bytes, i);
            let b = if src == IntSrc::Vv {
                processor
                    .hart
                    .vector_state
                    .read_element(src1 as usize, cfg.sew_bytes, i)
            } else {
                scalar
            };
            let result = op.apply(a, b, cfg.sew_bits);
            processor
                .hart
                .vector_state
                .write_element(vd, cfg.sew_bytes, i, result);
        }
        i += 1;
    }
    finish_vector(processor);
    Ok(())
}

fn int_cmp(
    processor: &mut Processor<'_>,
    word: u32,
    op: IntCmpOp,
    src: IntSrc,
) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let vd = fields::destination(word) as usize;
    let vs2 = fields::source2(word) as usize;
    let src1 = fields::source1(word);
    let unmasked = vm_unmasked(word);
    let mask = sew_mask(cfg.sew_bits);
    let scalar = match src {
        IntSrc::Vx => processor.read(src1) & mask,
        IntSrc::ViSigned => simm5(word) & mask,
        _ => 0,
    };
    let vl = processor.hart.csrs.vl as usize;
    let vstart = processor.hart.csrs.vstart as usize;
    let mut results = [0u8; MAX_VLEN_BYTES];
    let mut written = [0u8; MAX_VLEN_BYTES];
    let mut i = vstart;
    while i < vl {
        if is_active(processor, unmasked, i) {
            let ua = processor
                .hart
                .vector_state
                .read_element(vs2, cfg.sew_bytes, i)
                & mask;
            let ub = if src == IntSrc::Vv {
                processor
                    .hart
                    .vector_state
                    .read_element(src1 as usize, cfg.sew_bytes, i)
                    & mask
            } else {
                scalar
            };
            let sa = sign_extend_sew(ua, cfg.sew_bits);
            let sb = sign_extend_sew(ub, cfg.sew_bits);
            let cond = match op {
                IntCmpOp::Eq => ua == ub,
                IntCmpOp::Ne => ua != ub,
                IntCmpOp::Ltu => ua < ub,
                IntCmpOp::Lt => sa < sb,
                IntCmpOp::Leu => ua <= ub,
                IntCmpOp::Le => sa <= sb,
                IntCmpOp::Gtu => ua > ub,
                IntCmpOp::Gt => sa > sb,
            };
            let byte = i / 8;
            let bit = 1u8 << (i % 8);
            if byte < MAX_VLEN_BYTES {
                written[byte] |= bit;
                if cond {
                    results[byte] |= bit;
                }
            }
        }
        i += 1;
    }
    let mut b = 0;
    let vlenb = processor.hart.vector_state.vlen_bytes();
    while b < vlenb {
        if written[b] != 0 {
            let old = processor.hart.vector_state.regs[vd & 31][b];
            processor.hart.vector_state.regs[vd & 31][b] = (old & !written[b]) | results[b];
        }
        b += 1;
    }
    finish_vector(processor);
    Ok(())
}

fn int_ext(
    processor: &mut Processor<'_>,
    word: u32,
    divisor: usize,
    signed: bool,
) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    if cfg.sew_bytes < divisor {
        return Err(processor.illegal());
    }
    let src_bytes = cfg.sew_bytes / divisor;
    let src_bits = (src_bytes * 8) as u32;
    let vd = fields::destination(word) as usize;
    let vs2 = fields::source2(word) as usize;
    let unmasked = vm_unmasked(word);
    let vl = processor.hart.csrs.vl as usize;
    let mask = sew_mask(cfg.sew_bits);
    let mut i = vl;
    let vstart = processor.hart.csrs.vstart as usize;
    while i > vstart {
        i -= 1;
        if is_active(processor, unmasked, i) {
            let raw = processor.hart.vector_state.read_element(vs2, src_bytes, i);
            let val = if signed {
                sign_extend_sew(raw, src_bits).cast_unsigned() & mask
            } else {
                raw & mask
            };
            processor
                .hart
                .vector_state
                .write_element(vd, cfg.sew_bytes, i, val);
        }
    }
    finish_vector(processor);
    Ok(())
}

fn int_mac(
    processor: &mut Processor<'_>,
    word: u32,
    op: IntMacOp,
    is_vx: bool,
) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let vd = fields::destination(word) as usize;
    let vs2 = fields::source2(word) as usize;
    let src1 = fields::source1(word);
    let unmasked = vm_unmasked(word);
    let mask = sew_mask(cfg.sew_bits);
    let scalar = if is_vx { processor.read(src1) } else { 0 };
    let vl = processor.hart.csrs.vl as usize;
    let mut i = processor.hart.csrs.vstart as usize;
    while i < vl {
        if is_active(processor, unmasked, i) {
            let v2 = processor
                .hart
                .vector_state
                .read_element(vs2, cfg.sew_bytes, i);
            let v1 = if is_vx {
                scalar & mask
            } else {
                processor
                    .hart
                    .vector_state
                    .read_element(src1 as usize, cfg.sew_bytes, i)
            };
            let acc = processor
                .hart
                .vector_state
                .read_element(vd, cfg.sew_bytes, i);
            let result = match op {
                IntMacOp::Madd => v1.wrapping_mul(acc).wrapping_add(v2) & mask,
                IntMacOp::Nmsub => v2.wrapping_sub(v1.wrapping_mul(acc)) & mask,
                IntMacOp::Macc => v1.wrapping_mul(v2).wrapping_add(acc) & mask,
                IntMacOp::Nmsac => acc.wrapping_sub(v1.wrapping_mul(v2)) & mask,
            };
            processor
                .hart
                .vector_state
                .write_element(vd, cfg.sew_bytes, i, result);
        }
        i += 1;
    }
    finish_vector(processor);
    Ok(())
}

fn int_merge(processor: &mut Processor<'_>, word: u32, src: IntSrc) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let vd = fields::destination(word) as usize;
    let vs2 = fields::source2(word) as usize;
    let src1 = fields::source1(word);
    let mask = sew_mask(cfg.sew_bits);
    let scalar = match src {
        IntSrc::Vx => processor.read(src1) & mask,
        IntSrc::ViSigned => simm5(word) & mask,
        _ => 0,
    };
    let vl = processor.hart.csrs.vl as usize;
    let mut i = processor.hart.csrs.vstart as usize;
    while i < vl {
        let val = if processor.hart.vector_state.read_mask_bit(0, i) {
            if src == IntSrc::Vv {
                processor
                    .hart
                    .vector_state
                    .read_element(src1 as usize, cfg.sew_bytes, i)
            } else {
                scalar
            }
        } else {
            processor
                .hart
                .vector_state
                .read_element(vs2, cfg.sew_bytes, i)
        };
        processor
            .hart
            .vector_state
            .write_element(vd, cfg.sew_bytes, i, val);
        i += 1;
    }
    finish_vector(processor);
    Ok(())
}

fn int_move(processor: &mut Processor<'_>, word: u32, src: IntSrc) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let vd = fields::destination(word) as usize;
    let src1 = fields::source1(word);
    let mask = sew_mask(cfg.sew_bits);
    let scalar = match src {
        IntSrc::Vx => processor.read(src1) & mask,
        IntSrc::ViSigned => simm5(word) & mask,
        _ => 0,
    };
    let vl = processor.hart.csrs.vl as usize;
    let mut i = processor.hart.csrs.vstart as usize;
    while i < vl {
        let val = if src == IntSrc::Vv {
            processor
                .hart
                .vector_state
                .read_element(src1 as usize, cfg.sew_bytes, i)
        } else {
            scalar
        };
        processor
            .hart
            .vector_state
            .write_element(vd, cfg.sew_bytes, i, val);
        i += 1;
    }
    finish_vector(processor);
    Ok(())
}

fn int_red(processor: &mut Processor<'_>, word: u32, op: IntRedOp) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let vd = fields::destination(word) as usize;
    let vs2 = fields::source2(word) as usize;
    let vs1 = fields::source1(word) as usize;
    let unmasked = vm_unmasked(word);
    let mask = sew_mask(cfg.sew_bits);
    let vl = processor.hart.csrs.vl as usize;
    if vl > 0 {
        let mut acc = processor
            .hart
            .vector_state
            .read_element(vs1, cfg.sew_bytes, 0)
            & mask;
        let mut i = processor.hart.csrs.vstart as usize;
        while i < vl {
            if is_active(processor, unmasked, i) {
                let elem = processor
                    .hart
                    .vector_state
                    .read_element(vs2, cfg.sew_bytes, i)
                    & mask;
                let sa = sign_extend_sew(acc, cfg.sew_bits);
                let sb = sign_extend_sew(elem, cfg.sew_bits);
                acc = match op {
                    IntRedOp::Sum => acc.wrapping_add(elem) & mask,
                    IntRedOp::And => acc & elem,
                    IntRedOp::Or => acc | elem,
                    IntRedOp::Xor => acc ^ elem,
                    IntRedOp::Minu => {
                        if elem < acc {
                            elem
                        } else {
                            acc
                        }
                    }
                    IntRedOp::Maxu => {
                        if elem > acc {
                            elem
                        } else {
                            acc
                        }
                    }
                    IntRedOp::Min => {
                        if sb < sa {
                            elem
                        } else {
                            acc
                        }
                    }
                    IntRedOp::Max => {
                        if sb > sa {
                            elem
                        } else {
                            acc
                        }
                    }
                };
            }
            i += 1;
        }
        processor
            .hart
            .vector_state
            .write_element(vd, cfg.sew_bytes, 0, acc);
    }
    finish_vector(processor);
    Ok(())
}

fn is_active(processor: &Processor<'_>, unmasked: bool, index: usize) -> bool {
    unmasked || processor.hart.vector_state.read_mask_bit(0, index)
}

fn mask_bin(processor: &mut Processor<'_>, word: u32, op: MaskBinOp) -> Result<(), Trap> {
    let _cfg = active_config(processor)?;
    let vd = fields::destination(word) as usize;
    let vs2 = fields::source2(word) as usize;
    let vs1 = fields::source1(word) as usize;
    let vl = processor.hart.csrs.vl as usize;
    let mut i = processor.hart.csrs.vstart as usize;
    while i < vl {
        let a = processor.hart.vector_state.read_mask_bit(vs2, i);
        let b = processor.hart.vector_state.read_mask_bit(vs1, i);
        let res = match op {
            MaskBinOp::Andn => a && !b,
            MaskBinOp::And => a && b,
            MaskBinOp::Or => a || b,
            MaskBinOp::Xor => a ^ b,
            MaskBinOp::Orn => a || !b,
            MaskBinOp::Nand => !(a && b),
            MaskBinOp::Nor => !(a || b),
            MaskBinOp::Xnor => !(a ^ b),
        };
        processor.hart.vector_state.write_mask_bit(vd, i, res);
        i += 1;
    }
    finish_vector(processor);
    Ok(())
}

fn nf_fields(word: u32) -> usize {
    (((word >> 29) & 7) + 1) as usize
}

fn sew_mask(sew_bits: u32) -> u64 {
    if sew_bits >= 64 {
        u64::MAX
    } else {
        (1u64 << sew_bits) - 1
    }
}

fn sign_extend_sew(value: u64, sew_bits: u32) -> i64 {
    match sew_bits {
        8 => i64::from((value as u8).cast_signed()),
        16 => i64::from((value as u16).cast_signed()),
        32 => i64::from((value as u32).cast_signed()),
        _ => value.cast_signed(),
    }
}

fn simm5(word: u32) -> u64 {
    let raw = (word >> 15) & 31;
    if raw & 16 != 0 {
        u64::from(raw) | !0x1fu64
    } else {
        u64::from(raw)
    }
}

fn slide_down(processor: &mut Processor<'_>, word: u32, offset: u64) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let vd = fields::destination(word) as usize;
    let vs2 = fields::source2(word) as usize;
    let unmasked = vm_unmasked(word);
    let vl = processor.hart.csrs.vl as usize;
    let vlmax = cfg.vlmax as usize;
    let mut i = processor.hart.csrs.vstart as usize;
    while i < vl {
        if is_active(processor, unmasked, i) {
            let src_idx = (i as u64).saturating_add(offset);
            let val = if src_idx < vlmax as u64 {
                processor
                    .hart
                    .vector_state
                    .read_element(vs2, cfg.sew_bytes, src_idx as usize)
            } else {
                0
            };
            processor
                .hart
                .vector_state
                .write_element(vd, cfg.sew_bytes, i, val);
        }
        i += 1;
    }
    finish_vector(processor);
    Ok(())
}

fn slide_up(processor: &mut Processor<'_>, word: u32, offset: u64) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let vd = fields::destination(word) as usize;
    let vs2 = fields::source2(word) as usize;
    let unmasked = vm_unmasked(word);
    let vl = processor.hart.csrs.vl as usize;
    let vstart = processor.hart.csrs.vstart as usize;
    if vl > 0 && offset < vl as u64 {
        let off = offset as usize;
        let mut i = vl;
        while i > off && i > vstart {
            i -= 1;
            if is_active(processor, unmasked, i) {
                let val = processor
                    .hart
                    .vector_state
                    .read_element(vs2, cfg.sew_bytes, i - off);
                processor
                    .hart
                    .vector_state
                    .write_element(vd, cfg.sew_bytes, i, val);
            }
        }
    }
    finish_vector(processor);
    Ok(())
}

fn vector_load(processor: &mut Processor<'_>, word: u32, kind: LoadKind) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let vd = fields::destination(word) as usize;
    let rs1 = fields::source1(word);
    let rs2_or_vs2 = fields::source2(word);
    let unmasked = vm_unmasked(word);
    let nf = nf_fields(word);
    let vl = processor.hart.csrs.vl as usize;
    let vstart = processor.hart.csrs.vstart as usize;

    let (eew_bytes, fault_first, stride, index_bytes) = match kind {
        LoadKind::Unit(bytes, ff) => (bytes, ff, 0u64, 0usize),
        LoadKind::Strided(bytes) => (bytes, false, processor.read(rs2_or_vs2), 0usize),
        LoadKind::Indexed(idx_bytes) => (cfg.sew_bytes, false, 0u64, idx_bytes),
    };
    let field_reg_step = eew_emul_regs(&cfg, eew_bytes);

    let mut i = vstart;
    while i < vl {
        if is_active(processor, unmasked, i) {
            let elem_offset = match kind {
                LoadKind::Unit(_, _) => ((i * nf) * eew_bytes) as u64,
                LoadKind::Strided(_) => (i as u64).wrapping_mul(stride),
                LoadKind::Indexed(_) => {
                    processor
                        .hart
                        .vector_state
                        .read_element(rs2_or_vs2 as usize, index_bytes, i)
                }
            };
            let mut f = 0;
            while f < nf {
                let offset = elem_offset.wrapping_add((f * eew_bytes) as u64);
                let addr =
                    match processor.data_address(rs1, offset, eew_bytes as u64, DataAccess::Load) {
                        Ok(addr) => addr,
                        Err(trap) => {
                            if fault_first && i > 0 {
                                processor.hart.csrs.vl = i as u64;
                                finish_vector(processor);
                                return Ok(());
                            }
                            processor.hart.csrs.vstart = i as u64;
                            return Err(trap);
                        }
                    };
                let value = match processor.load(addr, eew_bytes as u64) {
                    Ok(v) => v,
                    Err(trap) => {
                        if fault_first && i > 0 {
                            processor.hart.csrs.vl = i as u64;
                            finish_vector(processor);
                            return Ok(());
                        }
                        processor.hart.csrs.vstart = i as u64;
                        return Err(trap);
                    }
                };
                let dest_reg = (vd + f * field_reg_step) & 31;
                processor
                    .hart
                    .vector_state
                    .write_element(dest_reg, eew_bytes, i, value);
                f += 1;
            }
        }
        i += 1;
    }
    finish_vector(processor);
    Ok(())
}

fn vector_store(processor: &mut Processor<'_>, word: u32, kind: StoreKind) -> Result<(), Trap> {
    let cfg = active_config(processor)?;
    let vs3 = fields::destination(word) as usize;
    let rs1 = fields::source1(word);
    let rs2_or_vs2 = fields::source2(word);
    let unmasked = vm_unmasked(word);
    let nf = nf_fields(word);
    let vl = processor.hart.csrs.vl as usize;
    let vstart = processor.hart.csrs.vstart as usize;

    let (eew_bytes, stride, index_bytes) = match kind {
        StoreKind::Unit(bytes) => (bytes, 0u64, 0usize),
        StoreKind::Strided(bytes) => (bytes, processor.read(rs2_or_vs2), 0usize),
        StoreKind::Indexed(idx_bytes) => (cfg.sew_bytes, 0u64, idx_bytes),
    };
    let field_reg_step = eew_emul_regs(&cfg, eew_bytes);

    let mut i = vstart;
    while i < vl {
        if is_active(processor, unmasked, i) {
            let elem_offset = match kind {
                StoreKind::Unit(_) => ((i * nf) * eew_bytes) as u64,
                StoreKind::Strided(_) => (i as u64).wrapping_mul(stride),
                StoreKind::Indexed(_) => {
                    processor
                        .hart
                        .vector_state
                        .read_element(rs2_or_vs2 as usize, index_bytes, i)
                }
            };
            let mut f = 0;
            while f < nf {
                let offset = elem_offset.wrapping_add((f * eew_bytes) as u64);
                let addr = match processor.data_address(
                    rs1,
                    offset,
                    eew_bytes as u64,
                    DataAccess::Store,
                ) {
                    Ok(addr) => addr,
                    Err(trap) => {
                        processor.hart.csrs.vstart = i as u64;
                        return Err(trap);
                    }
                };
                let src_reg = (vs3 + f * field_reg_step) & 31;
                let value = processor
                    .hart
                    .vector_state
                    .read_element(src_reg, eew_bytes, i);
                if let Err(trap) = processor.store(addr, eew_bytes as u64, value) {
                    processor.hart.csrs.vstart = i as u64;
                    return Err(trap);
                }
                f += 1;
            }
        }
        i += 1;
    }
    finish_vector(processor);
    Ok(())
}

fn vm_unmasked(word: u32) -> bool {
    (word >> 25) & 1 != 0
}

fn whole_load(
    processor: &mut Processor<'_>,
    word: u32,
    nreg: usize,
    eew_bytes: usize,
) -> Result<(), Trap> {
    processor.check_vector()?;
    let vd = fields::destination(word) as usize;
    let rs1 = fields::source1(word);
    let vlenb = processor.hart.vector_state.vlen_bytes();
    let total_elems = (nreg * vlenb) / eew_bytes;
    let vstart = processor.hart.csrs.vstart as usize;
    let mut i = vstart;
    while i < total_elems {
        let offset = (i * eew_bytes) as u64;
        let addr = match processor.data_address(rs1, offset, eew_bytes as u64, DataAccess::Load) {
            Ok(addr) => addr,
            Err(trap) => {
                processor.hart.csrs.vstart = i as u64;
                return Err(trap);
            }
        };
        let value = match processor.load(addr, eew_bytes as u64) {
            Ok(v) => v,
            Err(trap) => {
                processor.hart.csrs.vstart = i as u64;
                return Err(trap);
            }
        };
        processor
            .hart
            .vector_state
            .write_element(vd, eew_bytes, i, value);
        i += 1;
    }
    finish_vector(processor);
    Ok(())
}

fn whole_move(processor: &mut Processor<'_>, word: u32, nreg: usize) -> Result<(), Trap> {
    processor.check_vector()?;
    let vd = fields::destination(word) as usize;
    let vs2 = fields::source2(word) as usize;
    let mut r = 0;
    while r < nreg {
        processor
            .hart
            .vector_state
            .copy_register((vd + r) & 31, (vs2 + r) & 31);
        r += 1;
    }
    finish_vector(processor);
    Ok(())
}

fn whole_store(processor: &mut Processor<'_>, word: u32, nreg: usize) -> Result<(), Trap> {
    processor.check_vector()?;
    let vs3 = fields::destination(word) as usize;
    let rs1 = fields::source1(word);
    let vlenb = processor.hart.vector_state.vlen_bytes();
    let total_bytes = nreg * vlenb;
    let vstart = processor.hart.csrs.vstart as usize;
    let mut i = vstart;
    while i < total_bytes {
        let addr = match processor.data_address(rs1, i as u64, 1, DataAccess::Store) {
            Ok(addr) => addr,
            Err(trap) => {
                processor.hart.csrs.vstart = i as u64;
                return Err(trap);
            }
        };
        let byte = processor.hart.vector_state.read_element(vs3, 1, i);
        if let Err(trap) = processor.store(addr, 1, byte) {
            processor.hart.csrs.vstart = i as u64;
            return Err(trap);
        }
        i += 1;
    }
    finish_vector(processor);
    Ok(())
}

fn zimm5(word: u32) -> u64 {
    u64::from((word >> 15) & 31)
}
