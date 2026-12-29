// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::encoding::fields;

use crate::machine::float::FloatFormat;
use crate::machine::float_arithmetic;
use crate::machine::processor::Processor;
use crate::machine::trap::Trap;

#[inline(always)]
pub fn fcvtmod_w_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::to_integer_modular(a, FloatFormat::Double);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fleq_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let b = processor.read_float(fields::source2(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::less_or_equal_quiet(a, b, FloatFormat::Double);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fleq_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let b = processor.read_float(fields::source2(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::less_or_equal_quiet(a, b, FloatFormat::Half);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fleq_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let b = processor.read_float(fields::source2(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::less_or_equal_quiet(a, b, FloatFormat::Single);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fli_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let value = match fields::source1(word) {
        0 => 0xbff0_0000_0000_0000,
        1 => 0x0010_0000_0000_0000,
        2 => 0x3ef0_0000_0000_0000,
        3 => 0x3f00_0000_0000_0000,
        4 => 0x3f70_0000_0000_0000,
        5 => 0x3f80_0000_0000_0000,
        6 => 0x3fb0_0000_0000_0000,
        7 => 0x3fc0_0000_0000_0000,
        8 => 0x3fd0_0000_0000_0000,
        9 => 0x3fd4_0000_0000_0000,
        10 => 0x3fd8_0000_0000_0000,
        11 => 0x3fdc_0000_0000_0000,
        12 => 0x3fe0_0000_0000_0000,
        13 => 0x3fe4_0000_0000_0000,
        14 => 0x3fe8_0000_0000_0000,
        15 => 0x3fec_0000_0000_0000,
        16 => 0x3ff0_0000_0000_0000,
        17 => 0x3ff4_0000_0000_0000,
        18 => 0x3ff8_0000_0000_0000,
        19 => 0x3ffc_0000_0000_0000,
        20 => 0x4000_0000_0000_0000,
        21 => 0x4004_0000_0000_0000,
        22 => 0x4008_0000_0000_0000,
        23 => 0x4010_0000_0000_0000,
        24 => 0x4020_0000_0000_0000,
        25 => 0x4030_0000_0000_0000,
        26 => 0x4060_0000_0000_0000,
        27 => 0x4070_0000_0000_0000,
        28 => 0x40e0_0000_0000_0000,
        29 => 0x40f0_0000_0000_0000,
        30 => 0x7ff0_0000_0000_0000,
        _ => FloatFormat::Double.canonical_nan(),
    };
    processor.write_float(fields::destination(word), value, FloatFormat::Double);
    Ok(())
}

#[inline(always)]
pub fn fli_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let value = match fields::source1(word) {
        0 => 0xbc00,
        1 => 0x0400,
        2 => 0x0100,
        3 => 0x0200,
        4 => 0x1c00,
        5 => 0x2000,
        6 => 0x2c00,
        7 => 0x3000,
        8 => 0x3400,
        9 => 0x3500,
        10 => 0x3600,
        11 => 0x3700,
        12 => 0x3800,
        13 => 0x3900,
        14 => 0x3a00,
        15 => 0x3b00,
        16 => 0x3c00,
        17 => 0x3d00,
        18 => 0x3e00,
        19 => 0x3f00,
        20 => 0x4000,
        21 => 0x4100,
        22 => 0x4200,
        23 => 0x4400,
        24 => 0x4800,
        25 => 0x4c00,
        26 => 0x5800,
        27 => 0x5c00,
        28 => 0x7800,
        29 | 30 => 0x7c00,
        _ => FloatFormat::Half.canonical_nan(),
    };
    processor.write_float(fields::destination(word), value, FloatFormat::Half);
    Ok(())
}

#[inline(always)]
pub fn fli_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let value = match fields::source1(word) {
        0 => 0xbf80_0000,
        1 => 0x0080_0000,
        2 => 0x3780_0000,
        3 => 0x3800_0000,
        4 => 0x3b80_0000,
        5 => 0x3c00_0000,
        6 => 0x3d80_0000,
        7 => 0x3e00_0000,
        8 => 0x3e80_0000,
        9 => 0x3ea0_0000,
        10 => 0x3ec0_0000,
        11 => 0x3ee0_0000,
        12 => 0x3f00_0000,
        13 => 0x3f20_0000,
        14 => 0x3f40_0000,
        15 => 0x3f60_0000,
        16 => 0x3f80_0000,
        17 => 0x3fa0_0000,
        18 => 0x3fc0_0000,
        19 => 0x3fe0_0000,
        20 => 0x4000_0000,
        21 => 0x4020_0000,
        22 => 0x4040_0000,
        23 => 0x4080_0000,
        24 => 0x4100_0000,
        25 => 0x4180_0000,
        26 => 0x4300_0000,
        27 => 0x4380_0000,
        28 => 0x4700_0000,
        29 => 0x4780_0000,
        30 => 0x7f80_0000,
        _ => FloatFormat::Single.canonical_nan(),
    };
    processor.write_float(fields::destination(word), value, FloatFormat::Single);
    Ok(())
}

#[inline(always)]
pub fn fltq_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let b = processor.read_float(fields::source2(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::less_quiet(a, b, FloatFormat::Double);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fltq_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let b = processor.read_float(fields::source2(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::less_quiet(a, b, FloatFormat::Half);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fltq_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let b = processor.read_float(fields::source2(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::less_quiet(a, b, FloatFormat::Single);
    processor.write(fields::destination(word), result);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fmaxm_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let b = processor.read_float(fields::source2(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::maximum_propagating(a, b, FloatFormat::Double);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fmaxm_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let b = processor.read_float(fields::source2(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::maximum_propagating(a, b, FloatFormat::Half);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fmaxm_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let b = processor.read_float(fields::source2(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::maximum_propagating(a, b, FloatFormat::Single);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fminm_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let b = processor.read_float(fields::source2(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::minimum_propagating(a, b, FloatFormat::Double);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fminm_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let b = processor.read_float(fields::source2(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::minimum_propagating(a, b, FloatFormat::Half);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fminm_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let b = processor.read_float(fields::source2(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::minimum_propagating(a, b, FloatFormat::Single);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fmvh_x_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    processor.write(
        fields::destination(word),
        i64::from(((processor.read_float_bits(fields::source1(word)) >> 32) as u32).cast_signed())
            as u64,
    );
    Ok(())
}

#[inline(always)]
pub fn fmvp_d_x(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let low = processor.read(fields::source1(word)) & 0xffff_ffff;
    let high = processor.read(fields::source2(word)) & 0xffff_ffff;
    processor.write_float(
        fields::destination(word),
        (high << 32) | low,
        FloatFormat::Double,
    );
    Ok(())
}

#[inline(always)]
pub fn fround_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::round_to_integral(a, FloatFormat::Double, mode, false);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fround_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::round_to_integral(a, FloatFormat::Half, mode, false);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn fround_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::round_to_integral(a, FloatFormat::Single, mode, false);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn froundnx_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Double);
    let (result, flags) = float_arithmetic::round_to_integral(a, FloatFormat::Double, mode, true);
    processor.write_float(fields::destination(word), result, FloatFormat::Double);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn froundnx_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Half);
    let (result, flags) = float_arithmetic::round_to_integral(a, FloatFormat::Half, mode, true);
    processor.write_float(fields::destination(word), result, FloatFormat::Half);
    processor.accrue(flags);
    Ok(())
}

#[inline(always)]
pub fn froundnx_s(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.check_float()?;
    let mode = processor.rounding_mode(word)?;
    let a = processor.read_float(fields::source1(word), FloatFormat::Single);
    let (result, flags) = float_arithmetic::round_to_integral(a, FloatFormat::Single, mode, true);
    processor.write_float(fields::destination(word), result, FloatFormat::Single);
    processor.accrue(flags);
    Ok(())
}
