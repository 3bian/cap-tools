// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::encoding::fields;

use crate::isa::Xlen;
use crate::machine::arithmetic;
use crate::machine::processor::Processor;
use crate::machine::trap::Trap;

#[inline(always)]
pub fn andn(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), a & !b);
    Ok(())
}

#[inline(always)]
pub fn clz(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        arithmetic::count_leading_zeros(a, xlen),
    );
    Ok(())
}

#[inline(always)]
pub fn clzw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        u64::from((a as u32).leading_zeros()),
    );
    Ok(())
}

#[inline(always)]
pub fn cpop(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        u64::from(xlen.unsigned(a).count_ones()),
    );
    Ok(())
}

#[inline(always)]
pub fn cpopw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        u64::from((a as u32).count_ones()),
    );
    Ok(())
}

#[inline(always)]
pub fn ctz(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        arithmetic::count_trailing_zeros(a, xlen),
    );
    Ok(())
}

#[inline(always)]
pub fn ctzw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        u64::from((a as u32).trailing_zeros()),
    );
    Ok(())
}

#[inline(always)]
pub fn max(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        if a.cast_signed() > b.cast_signed() {
            a
        } else {
            b
        },
    );
    Ok(())
}

#[inline(always)]
pub fn maxu(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        if xlen.unsigned(a) > xlen.unsigned(b) {
            a
        } else {
            b
        },
    );
    Ok(())
}

#[inline(always)]
pub fn min(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        if a.cast_signed() < b.cast_signed() {
            a
        } else {
            b
        },
    );
    Ok(())
}

#[inline(always)]
pub fn minu(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        if xlen.unsigned(a) < xlen.unsigned(b) {
            a
        } else {
            b
        },
    );
    Ok(())
}

#[inline(always)]
pub fn orc_b(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), arithmetic::or_combine_bytes(a));
    Ok(())
}

#[inline(always)]
pub fn orn(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), a | !b);
    Ok(())
}

#[inline(always)]
pub fn rev8(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        arithmetic::reverse_bytes(a, xlen),
    );
    Ok(())
}

#[inline(always)]
pub fn rev8_rv32(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        arithmetic::reverse_bytes(a, xlen),
    );
    Ok(())
}

#[inline(always)]
pub fn rol(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        arithmetic::rotate_left(a, b, xlen),
    );
    Ok(())
}

#[inline(always)]
pub fn rolw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word)) as u32;
    let b = processor.read(fields::source2(word)) as u32;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(a.rotate_left(b & 31)),
    );
    Ok(())
}

#[inline(always)]
pub fn ror(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        arithmetic::rotate_right(a, b, xlen),
    );
    Ok(())
}

#[inline(always)]
pub fn rori(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let shift = u64::from(fields::shift_amount(word));
    if processor.xlen() == Xlen::Rv32 && shift >= 32 {
        return Err(processor.illegal());
    }
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        arithmetic::rotate_right(a, shift, xlen),
    );
    Ok(())
}

#[inline(always)]
pub fn roriw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word)) as u32;
    let shift = fields::shift_amount(word) & 31;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(a.rotate_right(shift)),
    );
    Ok(())
}

#[inline(always)]
pub fn rorw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word)) as u32;
    let b = processor.read(fields::source2(word)) as u32;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(a.rotate_right(b & 31)),
    );
    Ok(())
}

#[inline(always)]
pub fn sext_b(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), i64::from(a as i8) as u64);
    Ok(())
}

#[inline(always)]
pub fn sext_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), i64::from(a as i16) as u64);
    Ok(())
}

#[inline(always)]
pub fn xnor(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), !(a ^ b));
    Ok(())
}

#[inline(always)]
pub fn zext_h(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), a & 0xffff);
    Ok(())
}

#[inline(always)]
pub fn zext_h_rv32(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), a & 0xffff);
    Ok(())
}
