// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::encoding::fields;

use crate::machine::processor::Processor;
use crate::machine::trap::Trap;

#[inline(always)]
pub fn csrrc(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let csr = fields::csr(word);
    let source_register = fields::source1(word);
    let source = processor.read(source_register);
    processor.csr_access(csr, source_register != 0)?;
    let old = if true { processor.csr_read(csr)? } else { 0 };
    if source_register != 0 {
        processor.csr_write(csr, old & !source)?;
    }
    processor.write(fields::destination(word), old);
    Ok(())
}

#[inline(always)]
pub fn csrrci(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let csr = fields::csr(word);
    let source_register = fields::source1(word);
    let source = u64::from(source_register);
    processor.csr_access(csr, source_register != 0)?;
    let old = if true { processor.csr_read(csr)? } else { 0 };
    if source_register != 0 {
        processor.csr_write(csr, old & !source)?;
    }
    processor.write(fields::destination(word), old);
    Ok(())
}

#[inline(always)]
pub fn csrrs(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let csr = fields::csr(word);
    let source_register = fields::source1(word);
    let source = processor.read(source_register);
    processor.csr_access(csr, source_register != 0)?;
    let old = if true { processor.csr_read(csr)? } else { 0 };
    if source_register != 0 {
        processor.csr_write(csr, old | source)?;
    }
    processor.write(fields::destination(word), old);
    Ok(())
}

#[inline(always)]
pub fn csrrsi(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let csr = fields::csr(word);
    let source_register = fields::source1(word);
    let source = u64::from(source_register);
    processor.csr_access(csr, source_register != 0)?;
    let old = if true { processor.csr_read(csr)? } else { 0 };
    if source_register != 0 {
        processor.csr_write(csr, old | source)?;
    }
    processor.write(fields::destination(word), old);
    Ok(())
}

#[inline(always)]
pub fn csrrw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let csr = fields::csr(word);
    let source_register = fields::source1(word);
    let source = processor.read(source_register);
    processor.csr_access(csr, true)?;
    let old = if fields::destination(word) != 0 {
        processor.csr_read(csr)?
    } else {
        0
    };
    if true {
        processor.csr_write(csr, source)?;
    }
    processor.write(fields::destination(word), old);
    Ok(())
}

#[inline(always)]
pub fn csrrwi(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let csr = fields::csr(word);
    let source_register = fields::source1(word);
    let source = u64::from(source_register);
    processor.csr_access(csr, true)?;
    let old = if fields::destination(word) != 0 {
        processor.csr_read(csr)?
    } else {
        0
    };
    if true {
        processor.csr_write(csr, source)?;
    }
    processor.write(fields::destination(word), old);
    Ok(())
}
