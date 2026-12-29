// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::encoding::fields;

use crate::machine::float::FloatFormat;
use crate::machine::float_arithmetic;
use crate::machine::processor::Processor;
use crate::machine::trap::Trap;

#[inline(always)]
pub fn fadd_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let b = processor.read_float(fields::source2(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::add(a, b, FloatFormat::Half, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fclass_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    processor.write(
        fields::destination(word),
        float_arithmetic::classify(a, FloatFormat::Half),
    );
    Ok(())
}

#[inline(always)]
pub fn fcvt_h_l(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read(fields::source1(word));
    let (result, flags) = float_arithmetic::from_integer(a, true, 64, FloatFormat::Half, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_h_lu(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read(fields::source1(word));
    let (result, flags) = float_arithmetic::from_integer(a, false, 64, FloatFormat::Half, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_h_w(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read(fields::source1(word));
    let (result, flags) = float_arithmetic::from_integer(a, true, 32, FloatFormat::Half, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_h_wu(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read(fields::source1(word));
    let (result, flags) = float_arithmetic::from_integer(a, false, 32, FloatFormat::Half, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_l_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::to_integer(a, FloatFormat::Half, mode, true, 64);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_lu_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::to_integer(a, FloatFormat::Half, mode, false, 64);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_w_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::to_integer(a, FloatFormat::Half, mode, true, 32);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_wu_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::to_integer(a, FloatFormat::Half, mode, false, 32);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fdiv_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let b = processor.read_float(fields::source2(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::divide(a, b, FloatFormat::Half, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn feq_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let b = processor.read_float(fields::source2(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::equal(a, b, FloatFormat::Half);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fle_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let b = processor.read_float(fields::source2(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::less_or_equal(a, b, FloatFormat::Half);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn flt_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let b = processor.read_float(fields::source2(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::less(a, b, FloatFormat::Half);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fmadd_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let b = processor.read_float(fields::source2(word), FloatFormat::Half);
    let c = processor.read_float(fields::source3(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::multiply_add(a, b, c, FloatFormat::Half, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fmax_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let b = processor.read_float(fields::source2(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::maximum(a, b, FloatFormat::Half);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fmin_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let b = processor.read_float(fields::source2(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::minimum(a, b, FloatFormat::Half);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fmsub_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let b = processor.read_float(fields::source2(word), FloatFormat::Half);
    let c = processor.read_float(fields::source3(word), FloatFormat::Half)
        ^ FloatFormat::Half.sign(true);
    let (result, flags) = float_arithmetic::multiply_add(a, b, c, FloatFormat::Half, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fmul_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let b = processor.read_float(fields::source2(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::multiply(a, b, FloatFormat::Half, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fnmadd_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half)
        ^ FloatFormat::Half.sign(true);
    let b = processor.read_float(fields::source2(word), FloatFormat::Half);
    let c = processor.read_float(fields::source3(word), FloatFormat::Half)
        ^ FloatFormat::Half.sign(true);
    let (result, flags) = float_arithmetic::multiply_add(a, b, c, FloatFormat::Half, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fnmsub_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half)
        ^ FloatFormat::Half.sign(true);
    let b = processor.read_float(fields::source2(word), FloatFormat::Half);
    let c = processor.read_float(fields::source3(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::multiply_add(a, b, c, FloatFormat::Half, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fsgnj_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let b = processor.read_float(fields::source2(word), FloatFormat::Half);
    let sign = FloatFormat::Half.sign(true);
    processor.write_float(
        fields::destination(word),
        (a & !sign) | (b & sign),
        FloatFormat::Half,
    );
    Ok(())
}

#[inline(always)]
pub fn fsgnjn_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let b = processor.read_float(fields::source2(word), FloatFormat::Half);
    let sign = FloatFormat::Half.sign(true);
    processor.write_float(
        fields::destination(word),
        (a & !sign) | (!b & sign),
        FloatFormat::Half,
    );
    Ok(())
}

#[inline(always)]
pub fn fsgnjx_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let b = processor.read_float(fields::source2(word), FloatFormat::Half);
    let sign = FloatFormat::Half.sign(true);
    processor.write_float(fields::destination(word), a ^ (b & sign), FloatFormat::Half);
    Ok(())
}

#[inline(always)]
pub fn fsqrt_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::square_root(a, FloatFormat::Half, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fsub_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let b = processor.read_float(fields::source2(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::subtract(a, b, FloatFormat::Half, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}
