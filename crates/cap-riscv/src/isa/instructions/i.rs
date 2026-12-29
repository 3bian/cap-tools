// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::encoding::fields;

use crate::isa::Xlen;
use crate::machine::arithmetic;
use crate::machine::processor::DataAccess;
use crate::machine::processor::Processor;
use crate::machine::trap::Trap;

#[inline(always)]
pub fn add(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), a.wrapping_add(b));
    Ok(())
}

#[inline(always)]
pub fn addi(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let immediate = fields::immediate_i(word);
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), a.wrapping_add(immediate));
    Ok(())
}

#[inline(always)]
pub fn addiw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word((a.wrapping_add(fields::immediate_i(word))) as u32),
    );
    Ok(())
}

#[inline(always)]
pub fn addw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word)) as u32;
    let b = processor.read(fields::source2(word)) as u32;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(a.wrapping_add(b)),
    );
    Ok(())
}

#[inline(always)]
pub fn and(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), a & b);
    Ok(())
}

#[inline(always)]
pub fn andi(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let immediate = fields::immediate_i(word);
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), a & immediate);
    Ok(())
}

#[inline(always)]
pub fn auipc(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let value = processor.pc().wrapping_add(fields::immediate_u(word));
    processor.write(fields::destination(word), value);
    Ok(())
}

#[inline(always)]
pub fn beq(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    if a == b {
        processor.jump(processor.pc().wrapping_add(fields::immediate_b(word)))?;
    }
    Ok(())
}

#[inline(always)]
pub fn bge(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    if a.cast_signed() >= b.cast_signed() {
        processor.jump(processor.pc().wrapping_add(fields::immediate_b(word)))?;
    }
    Ok(())
}

#[inline(always)]
pub fn bgeu(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    if xlen.unsigned(a) >= xlen.unsigned(b) {
        processor.jump(processor.pc().wrapping_add(fields::immediate_b(word)))?;
    }
    Ok(())
}

#[inline(always)]
pub fn blt(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    if a.cast_signed() < b.cast_signed() {
        processor.jump(processor.pc().wrapping_add(fields::immediate_b(word)))?;
    }
    Ok(())
}

#[inline(always)]
pub fn bltu(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    if xlen.unsigned(a) < xlen.unsigned(b) {
        processor.jump(processor.pc().wrapping_add(fields::immediate_b(word)))?;
    }
    Ok(())
}

#[inline(always)]
pub fn bne(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    if a != b {
        processor.jump(processor.pc().wrapping_add(fields::immediate_b(word)))?;
    }
    Ok(())
}

#[inline(always)]
pub fn ebreak(processor: &mut Processor<'_>, _word: u32) -> Result<(), Trap> {
    Err(processor.breakpoint())
}

#[inline(always)]
pub fn ecall(processor: &mut Processor<'_>, _word: u32) -> Result<(), Trap> {
    Err(processor.environment_call())
}

#[inline(always)]
pub fn fence(_processor: &mut Processor<'_>, _word: u32) -> Result<(), Trap> {
    Ok(())
}

#[inline(always)]
pub fn jal(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let link = processor.next_pc;
    processor.jump(processor.pc().wrapping_add(fields::immediate_j(word)))?;
    processor.write(fields::destination(word), link);
    Ok(())
}

#[inline(always)]
pub fn jalr(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let link = processor.next_pc;
    let target = processor
        .read(fields::source1(word))
        .wrapping_add(fields::immediate_i(word))
        & !1;
    processor.jump(target)?;
    processor.write(fields::destination(word), link);
    Ok(())
}

#[inline(always)]
pub fn lb(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(
        fields::source1(word),
        fields::immediate_i(word),
        1,
        DataAccess::Load,
    )?;
    let value = processor.load(address, 1)?;
    processor.write(fields::destination(word), i64::from(value as i8) as u64);
    Ok(())
}

#[inline(always)]
pub fn lbu(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(
        fields::source1(word),
        fields::immediate_i(word),
        1,
        DataAccess::Load,
    )?;
    let value = processor.load(address, 1)?;
    processor.write(fields::destination(word), value);
    Ok(())
}

#[inline(always)]
pub fn ld(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(
        fields::source1(word),
        fields::immediate_i(word),
        8,
        DataAccess::Load,
    )?;
    let value = processor.load(address, 8)?;
    processor.write(fields::destination(word), value);
    Ok(())
}

#[inline(always)]
pub fn lh(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(
        fields::source1(word),
        fields::immediate_i(word),
        2,
        DataAccess::Load,
    )?;
    let value = processor.load(address, 2)?;
    processor.write(fields::destination(word), i64::from(value as i16) as u64);
    Ok(())
}

#[inline(always)]
pub fn lhu(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(
        fields::source1(word),
        fields::immediate_i(word),
        2,
        DataAccess::Load,
    )?;
    let value = processor.load(address, 2)?;
    processor.write(fields::destination(word), value);
    Ok(())
}

#[inline(always)]
pub fn lui(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.write(fields::destination(word), fields::immediate_u(word));
    Ok(())
}

#[inline(always)]
pub fn lw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(
        fields::source1(word),
        fields::immediate_i(word),
        4,
        DataAccess::Load,
    )?;
    let value = processor.load(address, 4)?;
    processor.write(fields::destination(word), i64::from(value as i32) as u64);
    Ok(())
}

#[inline(always)]
pub fn lwu(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(
        fields::source1(word),
        fields::immediate_i(word),
        4,
        DataAccess::Load,
    )?;
    let value = processor.load(address, 4)?;
    processor.write(fields::destination(word), value);
    Ok(())
}

#[inline(always)]
pub fn or(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), a | b);
    Ok(())
}

#[inline(always)]
pub fn ori(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let immediate = fields::immediate_i(word);
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), a | immediate);
    Ok(())
}

#[inline(always)]
pub fn sb(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(
        fields::source1(word),
        fields::immediate_s(word),
        1,
        DataAccess::Store,
    )?;
    let value = processor.read(fields::source2(word));
    processor.store(address, 1, value)
}

#[inline(always)]
pub fn sd(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(
        fields::source1(word),
        fields::immediate_s(word),
        8,
        DataAccess::Store,
    )?;
    let value = processor.read(fields::source2(word));
    processor.store(address, 8, value)
}

#[inline(always)]
pub fn sh(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(
        fields::source1(word),
        fields::immediate_s(word),
        2,
        DataAccess::Store,
    )?;
    let value = processor.read(fields::source2(word));
    processor.store(address, 2, value)
}

#[inline(always)]
pub fn sll(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), a << (b & xlen.shift_mask()));
    Ok(())
}

#[inline(always)]
pub fn slli(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let shift = u64::from(fields::shift_amount(word));
    if processor.xlen() == Xlen::Rv32 && shift >= 32 {
        return Err(processor.illegal());
    }
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), a << shift);
    Ok(())
}

#[inline(always)]
pub fn slliw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word)) as u32;
    let shift = fields::shift_amount(word) & 31;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(a << shift),
    );
    Ok(())
}

#[inline(always)]
pub fn sllw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word)) as u32;
    let b = processor.read(fields::source2(word)) as u32;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(a << (b & 31)),
    );
    Ok(())
}

#[inline(always)]
pub fn slt(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        u64::from(a.cast_signed() < b.cast_signed()),
    );
    Ok(())
}

#[inline(always)]
pub fn slti(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let immediate = fields::immediate_i(word);
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        u64::from(a.cast_signed() < immediate.cast_signed()),
    );
    Ok(())
}

#[inline(always)]
pub fn sltiu(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let immediate = fields::immediate_i(word);
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        u64::from(xlen.unsigned(a) < xlen.unsigned(immediate)),
    );
    Ok(())
}

#[inline(always)]
pub fn sltu(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        u64::from(xlen.unsigned(a) < xlen.unsigned(b)),
    );
    Ok(())
}

#[inline(always)]
pub fn sra(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        (a.cast_signed() >> (b & xlen.shift_mask())) as u64,
    );
    Ok(())
}

#[inline(always)]
pub fn srai(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let shift = u64::from(fields::shift_amount(word));
    if processor.xlen() == Xlen::Rv32 && shift >= 32 {
        return Err(processor.illegal());
    }
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), (a.cast_signed() >> shift) as u64);
    Ok(())
}

#[inline(always)]
pub fn sraiw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word)) as i32;
    let shift = fields::shift_amount(word) & 31;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word((a >> shift) as u32),
    );
    Ok(())
}

#[inline(always)]
pub fn sraw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word)) as u32;
    let b = processor.read(fields::source2(word)) as u32;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word((a.cast_signed() >> (b & 31)) as u32),
    );
    Ok(())
}

#[inline(always)]
pub fn srl(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(
        fields::destination(word),
        xlen.unsigned(a) >> (b & xlen.shift_mask()),
    );
    Ok(())
}

#[inline(always)]
pub fn srli(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let shift = u64::from(fields::shift_amount(word));
    if processor.xlen() == Xlen::Rv32 && shift >= 32 {
        return Err(processor.illegal());
    }
    let a = processor.read(fields::source1(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), xlen.unsigned(a) >> shift);
    Ok(())
}

#[inline(always)]
pub fn srliw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word)) as u32;
    let shift = fields::shift_amount(word) & 31;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(a >> shift),
    );
    Ok(())
}

#[inline(always)]
pub fn srlw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word)) as u32;
    let b = processor.read(fields::source2(word)) as u32;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(a >> (b & 31)),
    );
    Ok(())
}

#[inline(always)]
pub fn sub(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), a.wrapping_sub(b));
    Ok(())
}

#[inline(always)]
pub fn subw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word)) as u32;
    let b = processor.read(fields::source2(word)) as u32;
    processor.write(
        fields::destination(word),
        arithmetic::sign_extend_word(a.wrapping_sub(b)),
    );
    Ok(())
}

#[inline(always)]
pub fn sw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let address = processor.data_address(
        fields::source1(word),
        fields::immediate_s(word),
        4,
        DataAccess::Store,
    )?;
    let value = processor.read(fields::source2(word));
    processor.store(address, 4, value)
}

#[inline(always)]
pub fn xor(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let b = processor.read(fields::source2(word));
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), a ^ b);
    Ok(())
}

#[inline(always)]
pub fn xori(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read(fields::source1(word));
    let immediate = fields::immediate_i(word);
    let xlen = processor.xlen();
    let _ = xlen;
    processor.write(fields::destination(word), a ^ immediate);
    Ok(())
}
