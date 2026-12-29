// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::encoding::fields;

use crate::machine::arithmetic;
use crate::machine::processor::Processor;
use crate::machine::trap::Trap;

#[inline(always)]
pub fn div(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), arithmetic::divide_signed(a, b));
    Ok(())
}

#[inline(always)]
pub fn divu(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        arithmetic::divide_unsigned(xlen.unsigned(a), xlen.unsigned(b)),
    );
    Ok(())
}

#[inline(always)]
pub fn divuw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word)) as u32;
    let b = processor.read(fields::source2(word)) as u32;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(
            arithmetic::divide_unsigned(u64::from(a), u64::from(b)) as u32
        ),
    );
    Ok(())
}

#[inline(always)]
pub fn divw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word)) as u32;
    let b = processor.read(fields::source2(word)) as u32;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(arithmetic::divide_signed(
            i64::from(u64::from(a) as i32) as u64,
            i64::from(u64::from(b) as i32) as u64,
        ) as u32),
    );
    Ok(())
}

#[inline(always)]
pub fn mul(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), a.wrapping_mul(b));
    Ok(())
}

#[inline(always)]
pub fn mulh(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        arithmetic::multiply_high_signed(a, b, xlen),
    );
    Ok(())
}

#[inline(always)]
pub fn mulhsu(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        arithmetic::multiply_high_signed_unsigned(a, b, xlen),
    );
    Ok(())
}

#[inline(always)]
pub fn mulhu(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        arithmetic::multiply_high_unsigned(a, b, xlen),
    );
    Ok(())
}

#[inline(always)]
pub fn mulw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word)) as u32;
    let b = processor.read(fields::source2(word)) as u32;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(a.wrapping_mul(b)),
    );
    Ok(())
}

#[inline(always)]
pub fn rem(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        arithmetic::remainder_signed(a, b),
    );
    Ok(())
}

#[inline(always)]
pub fn remu(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        arithmetic::remainder_unsigned(xlen.unsigned(a), xlen.unsigned(b)),
    );
    Ok(())
}

#[inline(always)]
pub fn remuw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word)) as u32;
    let b = processor.read(fields::source2(word)) as u32;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(
            arithmetic::remainder_unsigned(u64::from(a), u64::from(b)) as u32
        ),
    );
    Ok(())
}

#[inline(always)]
pub fn remw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word)) as u32;
    let b = processor.read(fields::source2(word)) as u32;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(arithmetic::remainder_signed(
            i64::from(u64::from(a) as i32) as u64,
            i64::from(u64::from(b) as i32) as u64,
        ) as u32),
    );
    Ok(())
}
