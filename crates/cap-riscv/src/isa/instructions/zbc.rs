// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::encoding::fields;

use crate::machine::arithmetic;
use crate::machine::processor::Processor;
use crate::machine::trap::Trap;

#[inline(always)]
pub fn clmul(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        arithmetic::carryless_multiply_low(a, b, xlen),
    );
    Ok(())
}

#[inline(always)]
pub fn clmulh(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        arithmetic::carryless_multiply_high(a, b, xlen),
    );
    Ok(())
}

#[inline(always)]
pub fn clmulr(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        arithmetic::carryless_multiply_reversed(a, b, xlen),
    );
    Ok(())
}
