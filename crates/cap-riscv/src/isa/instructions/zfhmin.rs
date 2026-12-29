// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::encoding::fields;

use crate::machine::float::FloatFormat;
use crate::machine::float_arithmetic;
use crate::machine::processor::DataAccess;
use crate::machine::processor::Processor;
use crate::machine::trap::Trap;

#[inline(always)]
pub fn fcvt_d_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let (result, flags) =
        float_arithmetic::convert(a, FloatFormat::Half, FloatFormat::Double, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_h_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let (result, flags) =
        float_arithmetic::convert(a, FloatFormat::Double, FloatFormat::Half, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_h_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let (result, flags) =
        float_arithmetic::convert(a, FloatFormat::Single, FloatFormat::Half, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fcvt_s_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let (result, flags) =
        float_arithmetic::convert(a, FloatFormat::Half, FloatFormat::Single, mode);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn flh(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let address = processor.data_address(
        fields::source1(word),
        fields::immediate_i(word),
        2,
        DataAccess::Load,
    )?;
    let value = processor.load(address, 2)?;
    processor.write_float(fields::destination(word), value, FloatFormat::Half);
    Ok(())
}

#[inline(always)]
pub fn fmv_h_x(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let value = processor.read(fields::source1(word));
    processor.write_float(fields::destination(word), value & 0xffff, FloatFormat::Half);
    Ok(())
}

#[inline(always)]
pub fn fmv_x_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    processor.write(
        fields::destination(word),
        i64::from((processor.read_float_bits(fields::source1(word)) as u16).cast_signed()) as u64,
    );
    Ok(())
}

#[inline(always)]
pub fn fsh(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let address = processor.data_address(
        fields::source1(word),
        fields::immediate_s(word),
        2,
        DataAccess::Store,
    )?;
    let value = processor.read_float_bits(fields::source2(word)) & 0xffff;
    processor.store(address, 2, value)
}
