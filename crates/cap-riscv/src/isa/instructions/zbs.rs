// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::encoding::fields;

use crate::isa::Xlen;
use crate::machine::processor::Processor;
use crate::machine::trap::Trap;

#[inline(always)]
pub fn bclr(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        a & !(1 << (b & xlen.shift_mask())),
    );
    Ok(())
}

#[inline(always)]
pub fn bclri(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let shift = u64::from(fields::shift_amount(word));
    if processor.xlen() == Xlen::Rv32 && shift >= 32 {
        return Err(processor.illegal());
    }
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), a & !(1 << shift));
    Ok(())
}

#[inline(always)]
pub fn bext(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        (xlen.unsigned(a) >> (b & xlen.shift_mask())) & 1,
    );
    Ok(())
}

#[inline(always)]
pub fn bexti(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let shift = u64::from(fields::shift_amount(word));
    if processor.xlen() == Xlen::Rv32 && shift >= 32 {
        return Err(processor.illegal());
    }
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), (xlen.unsigned(a) >> shift) & 1);
    Ok(())
}

#[inline(always)]
pub fn binv(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        a ^ (1 << (b & xlen.shift_mask())),
    );
    Ok(())
}

#[inline(always)]
pub fn binvi(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let shift = u64::from(fields::shift_amount(word));
    if processor.xlen() == Xlen::Rv32 && shift >= 32 {
        return Err(processor.illegal());
    }
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), a ^ (1 << shift));
    Ok(())
}

#[inline(always)]
pub fn bset(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        a | (1 << (b & xlen.shift_mask())),
    );
    Ok(())
}

#[inline(always)]
pub fn bseti(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let shift = u64::from(fields::shift_amount(word));
    if processor.xlen() == Xlen::Rv32 && shift >= 32 {
        return Err(processor.illegal());
    }
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), a | (1 << shift));
    Ok(())
}
