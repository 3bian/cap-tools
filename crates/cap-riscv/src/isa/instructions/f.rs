// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::encoding::fields;

use crate::machine::float::FloatFormat;
use crate::machine::float_arithmetic;
use crate::machine::processor::DataAccess;
use crate::machine::processor::Processor;
use crate::machine::trap::Trap;

#[inline(always)]
pub fn fadd_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let b = processor.read_float(fields::source2(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::add(a, b, FloatFormat::Single, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fclass_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    processor.write(
        fields::destination(word),
        float_arithmetic::classify(a, FloatFormat::Single),
    );
    Ok(())
}

#[inline(always)]
pub fn fcvt_l_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::to_integer(a, FloatFormat::Single, mode, true, 64);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_lu_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::to_integer(a, FloatFormat::Single, mode, false, 64);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_s_l(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read(fields::source1(word));
    let (result, flags) = float_arithmetic::from_integer(a, true, 64, FloatFormat::Single, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_s_lu(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read(fields::source1(word));
    let (result, flags) = float_arithmetic::from_integer(a, false, 64, FloatFormat::Single, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_s_w(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read(fields::source1(word));
    let (result, flags) = float_arithmetic::from_integer(a, true, 32, FloatFormat::Single, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_s_wu(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read(fields::source1(word));
    let (result, flags) = float_arithmetic::from_integer(a, false, 32, FloatFormat::Single, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_w_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::to_integer(a, FloatFormat::Single, mode, true, 32);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_wu_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::to_integer(a, FloatFormat::Single, mode, false, 32);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fdiv_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let b = processor.read_float(fields::source2(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::divide(a, b, FloatFormat::Single, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn feq_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let b = processor.read_float(fields::source2(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::equal(a, b, FloatFormat::Single);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fle_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let b = processor.read_float(fields::source2(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::less_or_equal(a, b, FloatFormat::Single);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn flt_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let b = processor.read_float(fields::source2(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::less(a, b, FloatFormat::Single);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn flw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let address = processor.data_address(
        fields::source1(word),
        fields::immediate_i(word),
        4,
        DataAccess::Load,
    )?;
    let value = processor.load(address, 4)?;
    processor.write_float(fields::destination(word), value, FloatFormat::Single);
    Ok(())
}

#[inline(always)]
pub fn fmadd_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let b = processor.read_float(fields::source2(word), FloatFormat::Single);
    let c = processor.read_float(fields::source3(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::multiply_add(a, b, c, FloatFormat::Single, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fmax_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let b = processor.read_float(fields::source2(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::maximum(a, b, FloatFormat::Single);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fmin_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let b = processor.read_float(fields::source2(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::minimum(a, b, FloatFormat::Single);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fmsub_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let b = processor.read_float(fields::source2(word), FloatFormat::Single);
    let c = processor.read_float(fields::source3(word), FloatFormat::Single)
        ^ FloatFormat::Single.sign(true);
    let (result, flags) = float_arithmetic::multiply_add(a, b, c, FloatFormat::Single, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fmul_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let b = processor.read_float(fields::source2(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::multiply(a, b, FloatFormat::Single, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fmv_w_x(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let value = processor.read(fields::source1(word));
    processor.write_float(
        fields::destination(word),
        value & 0xffff_ffff,
        FloatFormat::Single,
    );
    Ok(())
}

#[inline(always)]
pub fn fmv_x_w(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    processor.write(
        fields::destination(word),
        i64::from((processor.read_float_bits(fields::source1(word)) as u32).cast_signed()) as u64,
    );
    Ok(())
}

#[inline(always)]
pub fn fnmadd_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single)
        ^ FloatFormat::Single.sign(true);
    let b = processor.read_float(fields::source2(word), FloatFormat::Single);
    let c = processor.read_float(fields::source3(word), FloatFormat::Single)
        ^ FloatFormat::Single.sign(true);
    let (result, flags) = float_arithmetic::multiply_add(a, b, c, FloatFormat::Single, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fnmsub_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single)
        ^ FloatFormat::Single.sign(true);
    let b = processor.read_float(fields::source2(word), FloatFormat::Single);
    let c = processor.read_float(fields::source3(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::multiply_add(a, b, c, FloatFormat::Single, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fsgnj_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let b = processor.read_float(fields::source2(word), FloatFormat::Single);
    let sign = FloatFormat::Single.sign(true);
    processor.write_float(
        fields::destination(word),
        (a & !sign) | (b & sign),
        FloatFormat::Single,
    );
    Ok(())
}

#[inline(always)]
pub fn fsgnjn_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let b = processor.read_float(fields::source2(word), FloatFormat::Single);
    let sign = FloatFormat::Single.sign(true);
    processor.write_float(
        fields::destination(word),
        (a & !sign) | (!b & sign),
        FloatFormat::Single,
    );
    Ok(())
}

#[inline(always)]
pub fn fsgnjx_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let b = processor.read_float(fields::source2(word), FloatFormat::Single);
    let sign = FloatFormat::Single.sign(true);
    processor.write_float(
        fields::destination(word),
        a ^ (b & sign),
        FloatFormat::Single,
    );
    Ok(())
}

#[inline(always)]
pub fn fsqrt_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::square_root(a, FloatFormat::Single, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fsub_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let b = processor.read_float(fields::source2(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::subtract(a, b, FloatFormat::Single, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fsw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let address = processor.data_address(
        fields::source1(word),
        fields::immediate_s(word),
        4,
        DataAccess::Store,
    )?;
    let value = processor.read_float_bits(fields::source2(word)) & 0xffff_ffff;
    processor.store(address, 4, value)
}
