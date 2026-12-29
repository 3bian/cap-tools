// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::capability::cheriot::Capability;
use cap_common_riscv::encoding::fields;

use crate::machine::processor::Processor;
use crate::machine::status;
use crate::machine::trap::CapabilityException;
use crate::machine::trap::Trap;

#[inline(always)]
pub fn auicgp(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let global = processor.read_capability(3);
    let result = global.increment_address((fields::immediate_u(word).cast_signed() >> 1) as u32);
    let representable = result.exact;
    let changed = result.capability;
    processor.write_capability(
        fields::destination(word),
        changed.cleared_if(global.is_sealed() || !representable),
    );
    Ok(())
}

#[inline(always)]
pub fn auipcc(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let pcc = processor.hart.capability_registers.pcc;
    let address =
        (processor.pc() as u32).wrapping_add((fields::immediate_u(word).cast_signed() >> 1) as u32);
    let result = pcc.set_address(address);
    let representable = result.exact;
    let changed = result.capability;
    processor.write_capability(
        fields::destination(word),
        changed.cleared_if(!representable),
    );
    Ok(())
}

#[inline(always)]
pub fn camoswap_c(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let value = processor.read_capability(fields::source2(word));
    let old = processor.swap_capability(fields::source1(word), value)?;
    processor.write_capability(fields::destination(word), old);
    Ok(())
}

#[inline(always)]
pub fn candperm(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    let mask = processor.read(fields::source2(word)) as u32 & 0xfff;
    let changed = capability
        .cleared_if(capability.is_sealed() && (mask | 1) != 0xfff)
        .with_permissions(capability.permissions() & mask);
    processor.write_capability(fields::destination(word), changed);
    Ok(())
}

#[inline(always)]
pub fn ccleartag(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    processor.write_capability(fields::destination(word), capability.cleared_if(true));
    Ok(())
}

#[inline(always)]
pub fn cgetaddr(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    processor.write(fields::destination(word), u64::from(capability.address));
    Ok(())
}

#[inline(always)]
pub fn cgetbase(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    processor.write(fields::destination(word), capability.base());
    Ok(())
}

#[inline(always)]
pub fn cgethigh(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    processor.write(fields::destination(word), capability.encode() >> 32);
    Ok(())
}

#[inline(always)]
pub fn cgetlen(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    processor.write(
        fields::destination(word),
        capability.length().min(0xffff_ffff),
    );
    Ok(())
}

#[inline(always)]
pub fn cgetperm(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    processor.write(
        fields::destination(word),
        u64::from(capability.permissions()),
    );
    Ok(())
}

#[inline(always)]
pub fn cgettag(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    processor.write(fields::destination(word), u64::from(capability.tag));
    Ok(())
}

#[inline(always)]
pub fn cgettop(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    processor.write(fields::destination(word), capability.top().min(0xffff_ffff));
    Ok(())
}

#[inline(always)]
pub fn cgettype(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    processor.write(fields::destination(word), u64::from(capability.object_type));
    Ok(())
}

#[inline(always)]
pub fn cincaddr(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    let address = capability
        .address
        .wrapping_add(processor.read(fields::source2(word)) as u32);
    let result = capability
        .cleared_if(capability.is_sealed())
        .set_address(address);
    let representable = result.exact;
    let changed = result.capability;
    processor.write_capability(
        fields::destination(word),
        changed.cleared_if(!representable),
    );
    Ok(())
}

#[inline(always)]
pub fn cincaddrimm(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    let address = capability
        .address
        .wrapping_add(fields::immediate_i(word) as u32);
    let result = capability
        .cleared_if(capability.is_sealed())
        .set_address(address);
    let representable = result.exact;
    let changed = result.capability;
    processor.write_capability(
        fields::destination(word),
        changed.cleared_if(!representable),
    );
    Ok(())
}

#[inline(always)]
pub fn cjal(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let link = processor.link_capability();
    let destination = fields::destination(word);
    let target = processor.pc().wrapping_add(fields::immediate_j(word));
    processor.registers_valid()?;
    processor.jump(target)?;
    if destination == 1 {
        let object_type = if processor.hart.csrs.mstatus & status::MIE != 0 {
            5
        } else {
            4
        };
        processor.write_capability(destination, link.sealed_as(object_type));
    } else {
        processor.write_capability(destination, link);
    }
    Ok(())
}

#[inline(always)]
pub fn cjalr(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let source = fields::source1(word);
    let capability = processor.read_capability(source);
    let destination = fields::destination(word);
    let immediate = fields::immediate_i(word);
    let target = u64::from(capability.address.wrapping_add(immediate as u32) & !1);
    let allowed = if destination == 0 && source == 1 {
        capability.backward_sentry()
    } else if destination == 1 {
        !capability.is_sealed() || capability.forward_sentry()
    } else {
        !capability.is_sealed() || capability.forward_inherit_sentry()
    };
    processor.registers_valid()?;
    let failure = if !capability.tag {
        Some(CapabilityException::Tag)
    } else if (capability.is_sealed() && immediate != 0) || !allowed {
        Some(CapabilityException::Seal)
    } else if !capability.execute {
        Some(CapabilityException::Execute)
    } else {
        None
    };
    if let Some(exception) = failure {
        return Err(processor.capability_exception(exception, source));
    }
    let link = processor.link_capability();
    processor.jump_capability(target, capability)?;
    if destination == 1 {
        let object_type = if processor.hart.csrs.mstatus & status::MIE != 0 {
            5
        } else {
            4
        };
        processor.write_capability(destination, link.sealed_as(object_type));
    } else {
        processor.write_capability(destination, link);
    }
    match capability.object_type {
        2 | 4 => processor.set_interrupt_enable(false),
        3 | 5 => processor.set_interrupt_enable(true),
        _ => {}
    }
    Ok(())
}

#[inline(always)]
pub fn clr_c(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.load_reserved_capability(fields::source1(word))?;
    processor.write_capability(fields::destination(word), capability);
    Ok(())
}

#[inline(always)]
pub fn cmove(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    processor.write_capability(fields::destination(word), capability);
    Ok(())
}

#[inline(always)]
pub fn cram(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let length = processor.read(fields::source1(word)) as u32;
    processor.write(
        fields::destination(word),
        u64::from(Capability::representable_mask(length)),
    );
    Ok(())
}

#[inline(always)]
pub fn crrl(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let length = processor.read(fields::source1(word)) as u32;
    processor.write(
        fields::destination(word),
        u64::from(Capability::representable_length(length)),
    );
    Ok(())
}

#[inline(always)]
pub fn csc_c(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let value = processor.read_capability(fields::source2(word));
    let stored = processor.store_conditional_capability(fields::source1(word), value)?;
    processor.write(fields::destination(word), if stored { 0 } else { 1 });
    Ok(())
}

#[inline(always)]
pub fn cseal(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    let authority = processor.read_capability(fields::source2(word));
    let object_type = authority.address;
    let base = authority.bounds().base;
    let top = authority.bounds().top;
    let permitted_type = if capability.execute {
        (1..=7).contains(&object_type)
    } else {
        (9..=15).contains(&object_type)
    };
    let permitted = authority.tag
        && !authority.is_sealed()
        && authority.seal
        && u64::from(object_type) >= base
        && u64::from(object_type) < top
        && permitted_type;
    let changed = capability
        .cleared_if(capability.is_sealed())
        .sealed_as(object_type & 0xf);
    processor.write_capability(fields::destination(word), changed.cleared_if(!permitted));
    Ok(())
}

#[inline(always)]
pub fn cseqx(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read_capability(fields::source1(word));
    let b = processor.read_capability(fields::source2(word));
    processor.write(
        fields::destination(word),
        u64::from(a.tag == b.tag && a.encode() == b.encode()),
    );
    Ok(())
}

#[inline(always)]
pub fn csetaddr(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    let address = processor.read(fields::source2(word)) as u32;
    let result = capability
        .cleared_if(capability.is_sealed())
        .set_address(address);
    let representable = result.exact;
    let changed = result.capability;
    processor.write_capability(
        fields::destination(word),
        changed.cleared_if(!representable),
    );
    Ok(())
}

#[inline(always)]
pub fn csetbounds(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    let length = processor.read(fields::source2(word)) as u32;
    let in_bounds = capability.in_bounds(capability.address, u64::from(length));
    let result = capability
        .cleared_if(capability.is_sealed())
        .set_bounds(capability.address, length);
    let exact = result.exact;
    let changed = result.capability;
    let valid = in_bounds;
    let _ = exact;
    processor.write_capability(fields::destination(word), changed.cleared_if(!valid));
    Ok(())
}

#[inline(always)]
pub fn csetboundsexact(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    let length = processor.read(fields::source2(word)) as u32;
    let in_bounds = capability.in_bounds(capability.address, u64::from(length));
    let result = capability
        .cleared_if(capability.is_sealed())
        .set_bounds(capability.address, length);
    let exact = result.exact;
    let changed = result.capability;
    let valid = in_bounds && exact;
    let _ = exact;
    processor.write_capability(fields::destination(word), changed.cleared_if(!valid));
    Ok(())
}

#[inline(always)]
pub fn csetboundsimm(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    let length = (word >> 20) & 0xfff;
    let in_bounds = capability.in_bounds(capability.address, u64::from(length));
    let result = capability
        .cleared_if(capability.is_sealed())
        .set_bounds(capability.address, length);
    let exact = result.exact;
    let changed = result.capability;
    let valid = in_bounds;
    let _ = exact;
    processor.write_capability(fields::destination(word), changed.cleared_if(!valid));
    Ok(())
}

#[inline(always)]
pub fn csetboundsrounddown(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    let length = processor.read(fields::source2(word)) as u32;
    let in_bounds = capability.in_bounds(capability.address, u64::from(length));
    let changed = capability
        .cleared_if(capability.is_sealed())
        .set_bounds_round_down(capability.address, length);
    let valid = in_bounds;
    processor.write_capability(fields::destination(word), changed.cleared_if(!valid));
    Ok(())
}

#[inline(always)]
pub fn csethigh(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    let high = processor.read(fields::source2(word));
    processor.write_capability(
        fields::destination(word),
        Capability::decode(false, (high << 32) | (capability.encode() & 0xffff_ffff)),
    );
    Ok(())
}

#[inline(always)]
pub fn cspecialrw(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let special = fields::source2(word);
    let source = fields::source1(word);
    if !(28..=31).contains(&special) {
        return Err(processor.illegal());
    }
    if !processor
        .hart
        .capability_registers
        .pcc
        .access_system_registers
    {
        return Err(processor
            .capability_exception(CapabilityException::AccessSystemRegisters, 32 + special));
    }
    let mut value = processor.read_capability(source);
    processor.registers_valid()?;
    let registers = &mut processor.hart.capability_registers;
    let old = match special {
        28 => registers.mtcc,
        29 => registers.mtdc,
        30 => registers.mscratchc,
        _ => registers.mepcc,
    };
    if source != 0 {
        match special {
            28 => {
                let invalid = value.address & 3 != 0 || value.is_sealed() || !value.execute;
                value.address &= !3;
                registers.mtcc = value.cleared_if(invalid);
            }
            29 => registers.mtdc = value,
            30 => registers.mscratchc = value,
            _ => {
                let invalid = value.address & 1 != 0 || value.is_sealed() || !value.execute;
                value.address &= !1;
                registers.mepcc = value.cleared_if(invalid);
            }
        }
    }
    processor.write_capability(fields::destination(word), old);
    Ok(())
}

#[inline(always)]
pub fn csub(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let a = processor.read_capability(fields::source1(word)).address;
    let b = processor.read_capability(fields::source2(word)).address;
    processor.write(fields::destination(word), u64::from(a.wrapping_sub(b)));
    Ok(())
}

#[inline(always)]
pub fn ctestsubset(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let outer = processor.read_capability(fields::source1(word));
    let inner = processor.read_capability(fields::source2(word));
    let outer_base = outer.bounds().base;
    let outer_top = outer.bounds().top;
    let inner_base = inner.bounds().base;
    let inner_top = inner.bounds().top;
    let subset = outer.tag == inner.tag
        && inner_base >= outer_base
        && inner_top <= outer_top
        && inner.permissions() & outer.permissions() == inner.permissions();
    processor.write(fields::destination(word), u64::from(subset));
    Ok(())
}

#[inline(always)]
pub fn cunseal(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.read_capability(fields::source1(word));
    let authority = processor.read_capability(fields::source2(word));
    let permitted = authority.tag
        && capability.is_sealed()
        && !authority.is_sealed()
        && authority.in_bounds(capability.object_type, 1)
        && authority.unseal;
    let mut changed = capability.unsealed();
    changed.global = capability.global && authority.global;
    processor.write_capability(fields::destination(word), changed.cleared_if(!permitted));
    Ok(())
}

#[inline(always)]
pub fn lc(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let capability = processor.load_capability(fields::source1(word), fields::immediate_i(word))?;
    processor.write_capability(fields::destination(word), capability);
    Ok(())
}

#[inline(always)]
pub fn sc(processor: &mut Processor<'_>, word: u32) -> Result<(), Trap> {
    let value = processor.read_capability(fields::source2(word));
    processor.store_capability(fields::source1(word), fields::immediate_s(word), value)
}
