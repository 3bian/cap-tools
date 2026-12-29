// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::encoding::fields;

use crate::machine::arithmetic;
use crate::machine::processor::Amo;
use crate::machine::processor::DataAccess;
use crate::machine::processor::Processor;
use crate::machine::trap::Trap;

#[inline(always)]
pub fn amoadd_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 8, DataAccess::LoadStore)?;
    let b = processor.read(fields::source2(word));
    let old = processor.atomic(address, 8, Amo::Add, b)?;
    processor.write(fields::destination(word), old);
    Ok(())
}

#[inline(always)]
pub fn amoadd_w(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 4, DataAccess::LoadStore)?;
    let b = processor.read(fields::source2(word));
    let old = processor.atomic(address, 4, Amo::Add, b)?;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(old as u32),
    );
    Ok(())
}

#[inline(always)]
pub fn amoand_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 8, DataAccess::LoadStore)?;
    let b = processor.read(fields::source2(word));
    let old = processor.atomic(address, 8, Amo::And, b)?;
    processor.write(fields::destination(word), old);
    Ok(())
}

#[inline(always)]
pub fn amoand_w(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 4, DataAccess::LoadStore)?;
    let b = processor.read(fields::source2(word));
    let old = processor.atomic(address, 4, Amo::And, b)?;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(old as u32),
    );
    Ok(())
}

#[inline(always)]
pub fn amomax_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 8, DataAccess::LoadStore)?;
    let b = processor.read(fields::source2(word));
    let old = processor.atomic(address, 8, Amo::Max, b)?;
    processor.write(fields::destination(word), old);
    Ok(())
}

#[inline(always)]
pub fn amomax_w(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 4, DataAccess::LoadStore)?;
    let b = processor.read(fields::source2(word));
    let old = processor.atomic(address, 4, Amo::Max, b)?;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(old as u32),
    );
    Ok(())
}

#[inline(always)]
pub fn amomaxu_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 8, DataAccess::LoadStore)?;
    let b = processor.read(fields::source2(word));
    let old = processor.atomic(address, 8, Amo::Maxu, b)?;
    processor.write(fields::destination(word), old);
    Ok(())
}

#[inline(always)]
pub fn amomaxu_w(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 4, DataAccess::LoadStore)?;
    let b = processor.read(fields::source2(word));
    let old = processor.atomic(address, 4, Amo::Maxu, b)?;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(old as u32),
    );
    Ok(())
}

#[inline(always)]
pub fn amomin_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 8, DataAccess::LoadStore)?;
    let b = processor.read(fields::source2(word));
    let old = processor.atomic(address, 8, Amo::Min, b)?;
    processor.write(fields::destination(word), old);
    Ok(())
}

#[inline(always)]
pub fn amomin_w(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 4, DataAccess::LoadStore)?;
    let b = processor.read(fields::source2(word));
    let old = processor.atomic(address, 4, Amo::Min, b)?;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(old as u32),
    );
    Ok(())
}

#[inline(always)]
pub fn amominu_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 8, DataAccess::LoadStore)?;
    let b = processor.read(fields::source2(word));
    let old = processor.atomic(address, 8, Amo::Minu, b)?;
    processor.write(fields::destination(word), old);
    Ok(())
}

#[inline(always)]
pub fn amominu_w(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 4, DataAccess::LoadStore)?;
    let b = processor.read(fields::source2(word));
    let old = processor.atomic(address, 4, Amo::Minu, b)?;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(old as u32),
    );
    Ok(())
}

#[inline(always)]
pub fn amoor_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 8, DataAccess::LoadStore)?;
    let b = processor.read(fields::source2(word));
    let old = processor.atomic(address, 8, Amo::Or, b)?;
    processor.write(fields::destination(word), old);
    Ok(())
}

#[inline(always)]
pub fn amoor_w(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 4, DataAccess::LoadStore)?;
    let b = processor.read(fields::source2(word));
    let old = processor.atomic(address, 4, Amo::Or, b)?;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(old as u32),
    );
    Ok(())
}

#[inline(always)]
pub fn amoswap_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 8, DataAccess::LoadStore)?;
    let b = processor.read(fields::source2(word));
    let old = processor.atomic(address, 8, Amo::Swap, b)?;
    processor.write(fields::destination(word), old);
    Ok(())
}

#[inline(always)]
pub fn amoswap_w(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 4, DataAccess::LoadStore)?;
    let b = processor.read(fields::source2(word));
    let old = processor.atomic(address, 4, Amo::Swap, b)?;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(old as u32),
    );
    Ok(())
}

#[inline(always)]
pub fn amoxor_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 8, DataAccess::LoadStore)?;
    let b = processor.read(fields::source2(word));
    let old = processor.atomic(address, 8, Amo::Xor, b)?;
    processor.write(fields::destination(word), old);
    Ok(())
}

#[inline(always)]
pub fn amoxor_w(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 4, DataAccess::LoadStore)?;
    let b = processor.read(fields::source2(word));
    let old = processor.atomic(address, 4, Amo::Xor, b)?;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(old as u32),
    );
    Ok(())
}

#[inline(always)]
pub fn lr_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 8, DataAccess::Load)?;
    let value = processor.load_reserved(address, 8)?;
    processor.write(fields::destination(word), value);
    Ok(())
}

#[inline(always)]
pub fn lr_w(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 4, DataAccess::Load)?;
    let value = processor.load_reserved(address, 4)?;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(value as u32),
    );
    Ok(())
}

#[inline(always)]
pub fn sc_d(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 8, DataAccess::Store)?;
    let value = processor.read(fields::source2(word));
    let stored = processor.store_conditional(address, 8, value)?;
    processor.write(fields::destination(word), u64::from(!stored));
    Ok(())
}

#[inline(always)]
pub fn sc_w(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(fields::source1(word), 0, 4, DataAccess::Store)?;
    let value = processor.read(fields::source2(word));
    let stored = processor.store_conditional(address, 4, value)?;
    processor.write(fields::destination(word), u64::from(!stored));
    Ok(())
}
