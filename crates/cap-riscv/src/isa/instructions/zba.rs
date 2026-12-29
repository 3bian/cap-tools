// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::encoding::fields;

use crate::machine::processor::Processor;
use crate::machine::trap::Trap;

#[inline(always)]
pub fn add_uw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), (a & 0xffff_ffff).wrapping_add(b));
    Ok(())
}

#[inline(always)]
pub fn sh1add(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), (a << 1).wrapping_add(b));
    Ok(())
}

#[inline(always)]
pub fn sh1add_uw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        ((a & 0xffff_ffff) << 1).wrapping_add(b),
    );
    Ok(())
}

#[inline(always)]
pub fn sh2add(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), (a << 2).wrapping_add(b));
    Ok(())
}

#[inline(always)]
pub fn sh2add_uw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        ((a & 0xffff_ffff) << 2).wrapping_add(b),
    );
    Ok(())
}

#[inline(always)]
pub fn sh3add(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), (a << 3).wrapping_add(b));
    Ok(())
}

#[inline(always)]
pub fn sh3add_uw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        ((a & 0xffff_ffff) << 3).wrapping_add(b),
    );
    Ok(())
}

#[inline(always)]
pub fn slli_uw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let shift = u64::from(fields::shift_amount(word));
    let a = processor.read(fields::source1(word));
    processor.write(fields::destination(word), (a & 0xffff_ffff) << shift);
    Ok(())
}
