// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::isa::instructions::i;
use crate::isa::instructions::zicsr;
use crate::machine::processor::Processor;
use crate::machine::processor::y::CsrOperation;
use crate::machine::trap::Trap;
use cap_common_riscv::capability::y::Capability as Y128;
use cap_common_riscv::capability::y::POINTER_MODE_BIT;
use cap_common_riscv::capability::y::Permissions;
use cap_common_riscv::capability::y::PointerMode;
use cap_common_riscv::encoding::fields;
use cap_common_riscv::encoding::order::SLOTS;
use cap_common_riscv::encoding::word;
use cap_common_riscv::tables::set::Set;

const ADDRESS_LIMIT: u128 = 1 << 64;
const STACK_POINTER: u32 = 2;

#[inline(never)]
pub fn amoswap_y(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let loaded = processor.swap_y(fields::source1(word), fields::source2(word))?;
    processor.write_y(fields::destination(word), loaded);
    Ok(())
}

#[inline(never)]
pub fn lr_y(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let loaded = processor.load_reserved_y(fields::source1(word))?;
    processor.write_y(fields::destination(word), loaded);
    Ok(())
}

#[inline(never)]
pub fn ly(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let loaded = processor.load_y(fields::source1(word), fields::immediate_i(word))?;
    processor.write_y(fields::destination(word), loaded);
    Ok(())
}

#[inline(never)]
pub fn sc_y(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let stored = processor.store_conditional_y(fields::source1(word), fields::source2(word))?;
    processor.write(fields::destination(word), u64::from(!stored));
    Ok(())
}

#[inline(never)]
pub fn sy(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    processor.store_y(
        fields::source1(word),
        fields::immediate_s(word),
        fields::source2(word),
    )
}

#[inline(never)]
pub fn yadd(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let source = processor.read_y(fields::source1(word));
    let delta = processor.read(fields::source2(word));
    processor.write_y(fields::destination(word), source.increment_address(delta));
    Ok(())
}

#[inline(never)]
pub fn yaddi(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let source = processor.read_y(fields::source1(word));
    processor.write_y(
        fields::destination(word),
        source.increment_address(fields::immediate_i(word)),
    );
    Ok(())
}

#[inline(never)]
pub fn yaddrw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let source = processor.read_y(fields::source1(word));
    let address = processor.read(fields::source2(word));
    processor.write_y(
        fields::destination(word),
        source.set_address_checked(address, false),
    );
    Ok(())
}

#[inline(never)]
pub fn yamask(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let length = processor.read(fields::source1(word));
    processor.write(fields::destination(word), Y128::representable_mask(length));
    Ok(())
}

#[inline(never)]
pub fn auipc(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    if !processor.capability_mode() {
        return i::auipc(processor, word);
    }
    let address = processor.pc().wrapping_add(fields::immediate_u(word));
    let result = processor.pcc_y().set_address(address);
    let representable = result.exact;
    let moved = result.capability;
    processor.write_y(fields::destination(word), moved.cleared_if(!representable));
    Ok(())
}

#[inline(never)]
pub fn ybaser(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let source = processor.read_y(fields::source1(word));
    processor.write(
        fields::destination(word),
        match source.bounds() {
            Some(bounds) => bounds.base,
            None => 0,
        },
    );
    Ok(())
}

#[inline(never)]
pub fn ybld(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let authority = processor.read_y(fields::source1(word));
    let source = processor.read_y(fields::source2(word));
    let reserved_mode = !processor.zyhybrid() && source.metadata & POINTER_MODE_BIT != 0;
    let tag = authority.tag
        && !authority.is_sealed()
        && source.is_subset_of(&authority)
        && !reserved_mode;
    let mut result = source;
    result.tag = tag;
    processor.write_y(fields::destination(word), result);
    Ok(())
}

#[inline(never)]
pub fn ybndsrw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let length = processor.read(fields::source2(word));
    bounded(processor, word, length, false);
    Ok(())
}

#[inline(never)]
pub fn ybndsw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let length = processor.read(fields::source2(word));
    bounded(processor, word, length, true);
    Ok(())
}

#[inline(never)]
pub fn ybndswi(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    bounded(
        processor,
        word,
        immediate_length((word >> 20) & 0x1ff),
        true,
    );
    Ok(())
}

#[inline(never)]
pub fn csrrc(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let csr = fields::csr(word);
    if !Processor::is_capability_csr(csr) {
        return zicsr::csrrc(processor, word);
    }
    processor.y_csr(
        csr,
        fields::source1(word),
        fields::destination(word),
        CsrOperation::Clear,
        false,
    )
}

#[inline(never)]
pub fn csrrci(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let csr = fields::csr(word);
    if !Processor::is_capability_csr(csr) {
        return zicsr::csrrci(processor, word);
    }
    processor.y_csr(
        csr,
        fields::source1(word),
        fields::destination(word),
        CsrOperation::Clear,
        true,
    )
}

#[inline(never)]
pub fn csrrs(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let csr = fields::csr(word);
    if !Processor::is_capability_csr(csr) {
        return zicsr::csrrs(processor, word);
    }
    processor.y_csr(
        csr,
        fields::source1(word),
        fields::destination(word),
        CsrOperation::Set,
        false,
    )
}

#[inline(never)]
pub fn csrrsi(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let csr = fields::csr(word);
    if !Processor::is_capability_csr(csr) {
        return zicsr::csrrsi(processor, word);
    }
    processor.y_csr(
        csr,
        fields::source1(word),
        fields::destination(word),
        CsrOperation::Set,
        true,
    )
}

#[inline(never)]
pub fn csrrw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let csr = fields::csr(word);
    if !Processor::is_capability_csr(csr) {
        return zicsr::csrrw(processor, word);
    }
    processor.y_csr(
        csr,
        fields::source1(word),
        fields::destination(word),
        CsrOperation::Write,
        false,
    )
}

#[inline(never)]
pub fn csrrwi(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let csr = fields::csr(word);
    if !Processor::is_capability_csr(csr) {
        return zicsr::csrrwi(processor, word);
    }
    processor.y_csr(
        csr,
        fields::source1(word),
        fields::destination(word),
        CsrOperation::Write,
        true,
    )
}

#[inline(never)]
pub fn yeq(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let first = processor.read_y(fields::source1(word));
    let second = processor.read_y(fields::source2(word));
    processor.write(fields::destination(word), u64::from(first == second));
    Ok(())
}

#[inline(never)]
pub fn yhir(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let source = processor.read_y(fields::source1(word));
    processor.write(fields::destination(word), source.metadata);
    Ok(())
}

#[inline(never)]
pub fn yhiw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let low = processor.read(fields::source1(word));
    let high = processor.read(fields::source2(word));
    processor.write_y(
        fields::destination(word),
        Y128 {
            address: low,
            metadata: high,
            tag: false,
        },
    );
    Ok(())
}

#[inline(never)]
pub fn jal(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    if !processor.capability_mode() {
        return i::jal(processor, word);
    }
    let link = processor.link_y();
    processor.jump(processor.pc().wrapping_add(fields::immediate_j(word)))?;
    processor.write_y(fields::destination(word), link);
    Ok(())
}

#[inline(never)]
pub fn jalr(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    if !processor.capability_mode() {
        return i::jalr(processor, word);
    }
    let source = processor.read_y(fields::source1(word));
    let offset = fields::immediate_i(word);
    let target = source.address.wrapping_add(offset) & !1;
    let link = processor.link_y();
    let next = if offset == 0 && source.address & 1 == 0 {
        source.unsealed()
    } else {
        source
    };
    processor.jump_y(target, next)?;
    processor.write_y(fields::destination(word), link);
    Ok(())
}

#[inline(never)]
pub fn ylenr(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let source = processor.read_y(fields::source1(word));
    processor.write(fields::destination(word), saturated(source.length()));
    Ok(())
}

#[inline(never)]
pub fn ymoder(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let source = processor.read_y(fields::source1(word));
    processor.write(
        fields::destination(word),
        u64::from(source.mode() == PointerMode::Integer),
    );
    Ok(())
}

#[inline(never)]
pub fn ymodesw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let mode = if fields::source2(word) == 0 {
        PointerMode::Capability
    } else {
        PointerMode::Integer
    };
    processor.set_pointer_mode(mode);
    Ok(())
}

#[inline(never)]
pub fn ymodew(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    if fields::destination(word) == 0 {
        return Err(processor.illegal());
    }
    let source = processor.read_y(fields::source1(word));
    let mode = if processor.read(fields::source2(word)) & 1 == 1 {
        PointerMode::Integer
    } else {
        PointerMode::Capability
    };
    let condition = source.is_sealed() || source.is_malformed();
    let source = source.cleared_if(condition);
    let changed = if source.permissions().execute && !condition {
        source.with_mode(mode)
    } else {
        source
    };
    processor.write_y(fields::destination(word), changed);
    Ok(())
}

#[inline(never)]
pub fn ymv(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let source = processor.read_y(fields::source1(word));
    processor.write_y(fields::destination(word), source);
    Ok(())
}

#[inline(never)]
pub fn ypermc(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let source = processor.read_y(fields::source1(word));
    let mask = processor.read(fields::source2(word));
    let unpacked = Permissions::unpack(source.packed_permissions() & !mask);
    let changed = source
        .with_permissions(unpacked.permissions)
        .with_level(unpacked.level)
        .with_software_permissions(unpacked.software);
    let modified = changed.permission_bits() != source.permission_bits()
        || changed.software_permissions() != source.software_permissions();
    processor.write_y(
        fields::destination(word),
        changed.cleared_if((source.is_sealed() && modified) || source.is_malformed()),
    );
    Ok(())
}

#[inline(never)]
pub fn ypermr(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let source = processor.read_y(fields::source1(word));
    processor.write(fields::destination(word), source.packed_permissions());
    Ok(())
}

#[inline(never)]
pub fn yseale(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let source = processor.read_y(fields::source2(word));
    let sealed = source
        .cleared_if(source.is_sealed() || source.is_malformed())
        .sealed();
    processor.write_y(fields::destination(word), sealed);
    Ok(())
}

fn yshadd(processor: &mut Processor<'_>, word: u32, shift: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let source = processor.read_y(fields::source2(word));
    let delta = processor.read(fields::source1(word)) << shift;
    processor.write_y(fields::destination(word), source.increment_address(delta));
    Ok(())
}

#[inline(never)]
pub fn ysh1add(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    yshadd(processor, word, 1)
}

#[inline(never)]
pub fn ysh2add(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    yshadd(processor, word, 2)
}

#[inline(never)]
pub fn ysh3add(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    yshadd(processor, word, 3)
}

#[inline(never)]
pub fn ysh4add(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    yshadd(processor, word, 4)
}

#[inline(never)]
pub fn yss(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let first = processor.read_y(fields::source1(word));
    let second = processor.read_y(fields::source2(word));
    processor.write(
        fields::destination(word),
        u64::from(first.tag == second.tag && second.is_subset_of(&first)),
    );
    Ok(())
}

#[inline(never)]
pub fn ytagr(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let source = processor.read_y(fields::source1(word));
    processor.write(fields::destination(word), u64::from(source.tag));
    Ok(())
}

#[inline(never)]
pub fn ytopr(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let source = processor.read_y(fields::source1(word));
    processor.write(
        fields::destination(word),
        match source.bounds() {
            Some(bounds) => saturated(bounds.top),
            None => 0,
        },
    );
    Ok(())
}

#[inline(never)]
pub fn ytyper(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let source = processor.read_y(fields::source1(word));
    processor.write(fields::destination(word), u64::from(source.is_sealed()));
    Ok(())
}

#[inline(never)]
pub fn yunseals(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    processor.capability_registers_enabled()?;
    let authority = processor.read_y(fields::source1(word));
    let source = processor.read_y(fields::source2(word));
    let unsealed = source.unsealed();
    let tag = authority.tag
        && unsealed.tag
        && !authority.is_sealed()
        && source.is_sealed()
        && unsealed.is_subset_of(&authority);
    let mut result = unsealed;
    result.tag = tag;
    processor.write_y(fields::destination(word), result);
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CapabilityRows {
    pub yaddi: usize,
    pub ly: usize,
    pub sy: usize,
    pub ymv: usize,
}

impl CapabilityRows {
    pub const NONE: CapabilityRows = CapabilityRows {
        yaddi: 0,
        ly: 0,
        sy: 0,
        ymv: 0,
    };

    pub fn find(set: &Set) -> Option<CapabilityRows> {
        Some(CapabilityRows {
            yaddi: set.usable(b"yaddi")?,
            ly: set.usable(b"ly")?,
            sy: set.usable(b"sy")?,
            ymv: set.usable(b"ymv")?,
        })
    }
}

fn row_word(set: &Set, row: usize, first: u32, second: u32, immediate: i64) -> Option<u32> {
    let mut values = [0i64; SLOTS];
    values[0] = first as i64;
    values[1] = second as i64;
    values[2] = immediate;
    word::encode(set, row, &values).ok()
}

pub fn capability_mode_expansion(
    set: &Set,
    rows: &CapabilityRows,
    halfword: u16,
) -> Option<Option<u32>> {
    let bits = u32::from(halfword);
    let quadrant = bits & 3;
    let function = field(bits, 13, 3);
    if quadrant == 0 && function == 0 {
        let immediate = (field(bits, 11, 2) << 4)
            | (field(bits, 7, 4) << 6)
            | (field(bits, 6, 1) << 2)
            | (field(bits, 5, 1) << 3);
        if immediate == 0 {
            return None;
        }
        return Some(row_word(
            set,
            rows.yaddi,
            compact(bits, 2),
            STACK_POINTER,
            immediate as i64,
        ));
    }
    if quadrant == 0 && function == 1 {
        let immediate =
            (field(bits, 11, 2) << 4) | (field(bits, 10, 1) << 8) | (field(bits, 5, 2) << 6);
        return Some(row_word(
            set,
            rows.ly,
            compact(bits, 2),
            compact(bits, 7),
            immediate as i64,
        ));
    }
    if quadrant == 0 && function == 5 {
        let immediate =
            (field(bits, 11, 2) << 4) | (field(bits, 10, 1) << 8) | (field(bits, 5, 2) << 6);
        return Some(row_word(
            set,
            rows.sy,
            compact(bits, 2),
            compact(bits, 7),
            immediate as i64,
        ));
    }
    if (quadrant == 1 || quadrant == 2)
        && function == 0
        && field(bits, 12, 1) == 0
        && field(bits, 2, 5) == 0
        && wide(bits, 7) != 0
    {
        return Some(None);
    }
    if quadrant == 1 && function == 3 && wide(bits, 7) == STACK_POINTER {
        let immediate = (field(bits, 12, 1) << 9)
            | (field(bits, 6, 1) << 4)
            | (field(bits, 5, 1) << 6)
            | (field(bits, 3, 2) << 7)
            | (field(bits, 2, 1) << 5);
        if immediate == 0 {
            return None;
        }
        let signed = ((immediate << 22).cast_signed()) >> 22;
        return Some(row_word(
            set,
            rows.yaddi,
            STACK_POINTER,
            STACK_POINTER,
            signed as i64,
        ));
    }
    if quadrant == 1
        && function == 4
        && field(bits, 12, 1) == 0
        && field(bits, 10, 2) < 2
        && field(bits, 2, 5) == 0
    {
        return Some(None);
    }
    if quadrant == 2 && function == 1 {
        if wide(bits, 7) == 0 {
            return Some(None);
        }
        let immediate =
            (field(bits, 12, 1) << 5) | (field(bits, 6, 1) << 4) | (field(bits, 2, 4) << 6);
        return Some(row_word(
            set,
            rows.ly,
            wide(bits, 7),
            STACK_POINTER,
            immediate as i64,
        ));
    }
    if quadrant == 2
        && function == 4
        && field(bits, 12, 1) == 0
        && wide(bits, 7) != 0
        && wide(bits, 2) != 0
    {
        return Some(row_word(set, rows.ymv, wide(bits, 7), wide(bits, 2), 0));
    }
    if quadrant == 2 && function == 5 {
        let immediate = (field(bits, 11, 2) << 4) | (field(bits, 7, 4) << 6);
        return Some(row_word(
            set,
            rows.sy,
            wide(bits, 2),
            STACK_POINTER,
            immediate as i64,
        ));
    }
    None
}

fn field(bits: u32, shift: u32, width: u32) -> u32 {
    (bits >> shift) & ((1 << width) - 1)
}

fn compact(bits: u32, shift: u32) -> u32 {
    8 + field(bits, shift, 3)
}

fn wide(bits: u32, shift: u32) -> u32 {
    field(bits, shift, 5)
}

fn bounded(processor: &mut Processor<'_>, word: u32, length: u64, exact: bool) {
    let source = processor.read_y(fields::source1(word));
    let base = source.address;
    let top = u128::from(base) + u128::from(length);
    let inside = source.in_bounds_unwrapped(base, length);
    let result = source.set_bounds(base, top);
    let precise = result.exact;
    let changed = result.capability;
    let condition = !inside || (exact && !precise) || changed.is_malformed() || changed.is_sealed();
    processor.write_y(fields::destination(word), changed.cleared_if(condition));
}

fn immediate_length(immediate: u32) -> u64 {
    let value = if immediate == 0 {
        0x1000
    } else if immediate >> 8 == 0 {
        immediate
    } else if immediate >> 5 == 0b1000 {
        (1 << 8) | ((immediate & 0xf) << 4) | (((immediate >> 4) & 1) << 3)
    } else {
        (((immediate >> 5) & 7) << 9) | ((immediate & 0x1f) << 4)
    };
    u64::from(value)
}

fn saturated(value: u128) -> u64 {
    if value >= ADDRESS_LIMIT {
        u64::MAX
    } else {
        value as u64
    }
}
