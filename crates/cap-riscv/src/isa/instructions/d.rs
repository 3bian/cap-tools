// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::encoding::fields;

use crate::machine::float::FloatFormat;
use crate::machine::float_arithmetic;
use crate::machine::processor::DataAccess;
use crate::machine::processor::Processor;
use crate::machine::trap::Trap;

#[inline(always)]
pub fn fadd_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let b = processor.read_float(fields::source2(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::add(a, b, FloatFormat::Double, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fclass_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    processor.write(
        fields::destination(word),
        float_arithmetic::classify(a, FloatFormat::Double),
    );
    Ok(())
}

#[inline(always)]
pub fn fcvt_d_l(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read(fields::source1(word));
    let (result, flags) = float_arithmetic::from_integer(a, true, 64, FloatFormat::Double, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_d_lu(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read(fields::source1(word));
    let (result, flags) = float_arithmetic::from_integer(a, false, 64, FloatFormat::Double, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_d_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let (result, flags) =
        float_arithmetic::convert(a, FloatFormat::Single, FloatFormat::Double, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_d_w(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read(fields::source1(word));
    let (result, flags) = float_arithmetic::from_integer(a, true, 32, FloatFormat::Double, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_d_wu(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read(fields::source1(word));
    let (result, flags) = float_arithmetic::from_integer(a, false, 32, FloatFormat::Double, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_l_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::to_integer(a, FloatFormat::Double, mode, true, 64);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_lu_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::to_integer(a, FloatFormat::Double, mode, false, 64);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_s_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let (result, flags) =
        float_arithmetic::convert(a, FloatFormat::Double, FloatFormat::Single, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_w_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::to_integer(a, FloatFormat::Double, mode, true, 32);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_wu_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::to_integer(a, FloatFormat::Double, mode, false, 32);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fdiv_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let b = processor.read_float(fields::source2(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::divide(a, b, FloatFormat::Double, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn feq_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let b = processor.read_float(fields::source2(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::equal(a, b, FloatFormat::Double);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fld(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let address = processor.data_address(
        fields::source1(word),
        fields::immediate_i(word),
        8,
        DataAccess::Load,
    )?;
    let value = processor.load(address, 8)?;
    processor.write_float(fields::destination(word), value, FloatFormat::Double);
    Ok(())
}

#[inline(always)]
pub fn fle_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let b = processor.read_float(fields::source2(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::less_or_equal(a, b, FloatFormat::Double);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn flt_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let b = processor.read_float(fields::source2(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::less(a, b, FloatFormat::Double);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fmadd_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let b = processor.read_float(fields::source2(word), FloatFormat::Double);
    let c = processor.read_float(fields::source3(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::multiply_add(a, b, c, FloatFormat::Double, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fmax_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let b = processor.read_float(fields::source2(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::maximum(a, b, FloatFormat::Double);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fmin_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let b = processor.read_float(fields::source2(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::minimum(a, b, FloatFormat::Double);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fmsub_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let b = processor.read_float(fields::source2(word), FloatFormat::Double);
    let c = processor.read_float(fields::source3(word), FloatFormat::Double)
        ^ FloatFormat::Double.sign(true);
    let (result, flags) = float_arithmetic::multiply_add(a, b, c, FloatFormat::Double, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fmul_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let b = processor.read_float(fields::source2(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::multiply(a, b, FloatFormat::Double, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fmv_d_x(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let value = processor.read(fields::source1(word));
    processor.write_float(fields::destination(word), value, FloatFormat::Double);
    Ok(())
}

#[inline(always)]
pub fn fmv_x_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    processor.write(
        fields::destination(word),
        processor.read_float_bits(fields::source1(word)),
    );
    Ok(())
}

#[inline(always)]
pub fn fnmadd_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double)
        ^ FloatFormat::Double.sign(true);
    let b = processor.read_float(fields::source2(word), FloatFormat::Double);
    let c = processor.read_float(fields::source3(word), FloatFormat::Double)
        ^ FloatFormat::Double.sign(true);
    let (result, flags) = float_arithmetic::multiply_add(a, b, c, FloatFormat::Double, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fnmsub_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double)
        ^ FloatFormat::Double.sign(true);
    let b = processor.read_float(fields::source2(word), FloatFormat::Double);
    let c = processor.read_float(fields::source3(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::multiply_add(a, b, c, FloatFormat::Double, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fsd(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let address = processor.data_address(
        fields::source1(word),
        fields::immediate_s(word),
        8,
        DataAccess::Store,
    )?;
    let value = processor.read_float_bits(fields::source2(word));
    processor.store(address, 8, value)
}

#[inline(always)]
pub fn fsgnj_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let b = processor.read_float(fields::source2(word), FloatFormat::Double);
    let sign = FloatFormat::Double.sign(true);
    processor.write_float(
        fields::destination(word),
        (a & !sign) | (b & sign),
        FloatFormat::Double,
    );
    Ok(())
}

#[inline(always)]
pub fn fsgnjn_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let b = processor.read_float(fields::source2(word), FloatFormat::Double);
    let sign = FloatFormat::Double.sign(true);
    processor.write_float(
        fields::destination(word),
        (a & !sign) | (!b & sign),
        FloatFormat::Double,
    );
    Ok(())
}

#[inline(always)]
pub fn fsgnjx_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let b = processor.read_float(fields::source2(word), FloatFormat::Double);
    let sign = FloatFormat::Double.sign(true);
    processor.write_float(
        fields::destination(word),
        a ^ (b & sign),
        FloatFormat::Double,
    );
    Ok(())
}

#[inline(always)]
pub fn fsqrt_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::square_root(a, FloatFormat::Double, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fsub_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let b = processor.read_float(fields::source2(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::subtract(a, b, FloatFormat::Double, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}
