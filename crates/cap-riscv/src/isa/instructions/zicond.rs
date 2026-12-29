// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::encoding::fields;

use crate::machine::processor::Processor;
use crate::machine::trap::Trap;

#[inline(always)]
pub fn czero_eqz(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), if b == 0 { 0 } else { a });
    Ok(())
}

#[inline(always)]
pub fn czero_nez(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), if b != 0 { 0 } else { a });
    Ok(())
}
