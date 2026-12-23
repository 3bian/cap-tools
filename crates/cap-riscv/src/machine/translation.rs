// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::isa::Privilege;
use crate::isa::Xlen;
use crate::machine::bus::Bus;
use crate::machine::csr::Csrs;
use crate::machine::csr::ENVIRONMENT_ADUE;
use crate::machine::csr::ENVIRONMENT_PBMTE;
use crate::machine::processor::AccessKind;
use crate::machine::status;
use crate::machine::trap::ExceptionCause;
use crate::machine::trap::Trap;
use crate::protocol::sizes;

const ACCESSED: u64 = 1 << 6;
const DIRTY: u64 = 1 << 7;
const EXECUTE: u64 = 1 << 3;
const READ: u64 = 1 << 1;
const USER: u64 = 1 << 4;
const VALID: u64 = 1;
const WRITE: u64 = 1 << 2;

const PBMT_MASK: u64 = 3 << 61;
const ALWAYS_RESERVED_HIGH: u64 = (1 << 54) | (1 << 63);
pub const PTE_YR: u64 = 1 << 55;
pub const PTE_YRG: u64 = 1 << 56;
pub const PTE_YW: u64 = 1 << 57;
pub const PTE_YD: u64 = 1 << 58;
pub const PTE_Y: u64 = PTE_YD;
const PTE_RVY_LOW: u64 = PTE_YR | PTE_YRG | PTE_YW;
pub const PTE_CRG: u64 = 1 << 59;
pub const PTE_CW: u64 = 1 << 60;
const PTE_CHERI_EXT: u64 = PTE_CRG | PTE_CW;
const PTE_ALL_CHERI: u64 = PTE_RVY_LOW | PTE_YD | PTE_CHERI_EXT;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum CapabilityLoadPolicy {
    Normal,
    ClearTag,
    TrapIfTagged,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Translation {
    pub physical: u64,
    pub capability_load: CapabilityLoadPolicy,
}

#[inline(always)]
pub fn translate(
    bus: &mut Bus,
    csrs: &Csrs,
    privilege: Privilege,
    virtual_address: u64,
    access: AccessKind,
) -> Result<u64, Trap> {
    if privilege == Privilege::Machine || !csrs.supervisor {
        return Ok(virtual_address);
    }
    Ok(walk(bus, csrs, privilege, virtual_address, access, false, false)?.physical)
}

#[inline(always)]
pub fn translate_capability(
    bus: &mut Bus,
    csrs: &Csrs,
    privilege: Privilege,
    virtual_address: u64,
    access: AccessKind,
    store_tagged: bool,
) -> Result<Translation, Trap> {
    if privilege == Privilege::Machine || !csrs.supervisor {
        return Ok(Translation {
            physical: virtual_address,
            capability_load: CapabilityLoadPolicy::Normal,
        });
    }
    walk(
        bus,
        csrs,
        privilege,
        virtual_address,
        access,
        true,
        store_tagged,
    )
}

#[inline(never)]
fn walk(
    bus: &mut Bus,
    csrs: &Csrs,
    privilege: Privilege,
    virtual_address: u64,
    access: AccessKind,
    capability: bool,
    store_tagged: bool,
) -> Result<Translation, Trap> {
    let bare = Translation {
        physical: virtual_address,
        capability_load: CapabilityLoadPolicy::Normal,
    };
    let (levels, entry_size, index_bits, root) = match csrs.xlen {
        Xlen::Rv32 => {
            if csrs.satp >> 31 == 0 {
                return Ok(bare);
            }
            (
                2u32,
                4u64,
                10u32,
                (csrs.satp & 0x3f_ffff) * sizes::PAGE_SIZE,
            )
        }
        Xlen::Rv64 => {
            let (levels, sign_bit) = match csrs.satp >> 60 {
                8 => (3u32, 38u32),
                9 => (4u32, 47u32),
                10 => (5u32, 56u32),
                _ => return Ok(bare),
            };
            let upper = virtual_address.cast_signed() >> sign_bit;
            if upper != 0 && upper != -1 {
                return Err(Trap::exception(access.page_fault(), virtual_address));
            }
            (
                levels,
                8u64,
                9u32,
                (csrs.satp & 0xfff_ffff_ffff) * sizes::PAGE_SIZE,
            )
        }
    };
    let page_fault = Trap::exception(access.page_fault(), virtual_address);
    let index_mask = (1u64 << index_bits) - 1;
    let yrge = csrs.y && csrs.xlen == Xlen::Rv64 && csrs.mstatus & status::YRGE != 0;
    let mut table = root;
    let mut level = levels - 1;
    loop {
        let index = (virtual_address >> (12 + index_bits * level)) & index_mask;
        let entry_address = table + index * entry_size;
        if !bus.allows_guard(entry_address, entry_size, AccessKind::Load)
            || !csrs.physical_memory_protection.allows(
                entry_address,
                entry_size,
                AccessKind::Load,
                Privilege::Supervisor,
            )
        {
            return Err(Trap::exception(access.access_fault(), virtual_address));
        }
        let entry = match bus.read(entry_address, entry_size) {
            Some(entry) => entry,
            None => return Err(Trap::exception(access.access_fault(), virtual_address)),
        };
        if entry & VALID == 0 || (entry & READ == 0 && entry & WRITE != 0) {
            return Err(page_fault);
        }
        let page_number = match csrs.xlen {
            Xlen::Rv32 => (entry >> 10) & 0x3f_ffff,
            Xlen::Rv64 => (entry >> 10) & 0xfff_ffff_ffff,
        };
        if entry & (READ | EXECUTE) == 0 {
            if (csrs.xlen == Xlen::Rv64 && entry >> 54 != 0)
                || entry & (ACCESSED | DIRTY | USER) != 0
                || level == 0
            {
                return Err(page_fault);
            }
            level -= 1;
            table = page_number * sizes::PAGE_SIZE;
            continue;
        }
        if csrs.xlen == Xlen::Rv64 && entry >> 54 != 0 {
            if entry & ALWAYS_RESERVED_HIGH != 0 {
                return Err(page_fault);
            }
            let pbmt = entry & PBMT_MASK;
            if pbmt != 0 && (csrs.menvcfg & ENVIRONMENT_PBMTE == 0 || pbmt == PBMT_MASK) {
                return Err(page_fault);
            }
            if !csrs.y {
                if entry & PTE_ALL_CHERI != 0 {
                    return Err(page_fault);
                }
            } else if yrge {
                if entry & PTE_CHERI_EXT != 0 {
                    return Err(page_fault);
                }
            } else if entry & PTE_RVY_LOW != 0 {
                return Err(page_fault);
            }
        }
        let lower_mask = (1u64 << (index_bits * level)) - 1;
        if page_number & lower_mask != 0 {
            return Err(page_fault);
        }
        let user_page = entry & USER != 0;
        let privilege_allowed = match privilege {
            Privilege::User => user_page,
            Privilege::Supervisor => {
                !user_page || (access != AccessKind::Execute && csrs.mstatus & status::SUM != 0)
            }
            Privilege::Machine => true,
        };
        if !privilege_allowed {
            return Err(page_fault);
        }
        if csrs.y
            && csrs.xlen == Xlen::Rv64
            && capability
            && access == AccessKind::Store
            && store_tagged
        {
            let store_permitted = if yrge {
                entry & PTE_YW != 0
            } else {
                entry & (PTE_Y | PTE_CW) != 0
            };
            if !store_permitted {
                return Err(Trap::exception(
                    ExceptionCause::CheriStorePageFault,
                    virtual_address,
                ));
            }
        }
        let allowed = match access {
            AccessKind::Execute => entry & EXECUTE != 0,
            AccessKind::Load => {
                entry & READ != 0 || (csrs.mstatus & status::MXR != 0 && entry & EXECUTE != 0)
            }
            AccessKind::Store => entry & WRITE != 0,
        };
        if !allowed {
            return Err(page_fault);
        }
        let need_a = entry & ACCESSED == 0;
        let need_d = access == AccessKind::Store && entry & DIRTY == 0;
        let need_yd = csrs.y
            && csrs.xlen == Xlen::Rv64
            && capability
            && access == AccessKind::Store
            && store_tagged
            && yrge
            && entry & PTE_YD == 0;
        if need_a || need_d || need_yd {
            if csrs.menvcfg & ENVIRONMENT_ADUE != 0 {
                if !bus.allows_guard(entry_address, entry_size, AccessKind::Store)
                    || !csrs.physical_memory_protection.allows(
                        entry_address,
                        entry_size,
                        AccessKind::Store,
                        Privilege::Supervisor,
                    )
                {
                    return Err(Trap::exception(access.access_fault(), virtual_address));
                }
                let mut updated = entry | ACCESSED;
                if access == AccessKind::Store {
                    updated |= DIRTY;
                }
                if need_yd {
                    updated |= PTE_YD;
                }
                if !bus.write(entry_address, entry_size, updated) {
                    return Err(Trap::exception(access.access_fault(), virtual_address));
                }
            } else if need_yd {
                return Err(Trap::exception(
                    ExceptionCause::CheriStorePageFault,
                    virtual_address,
                ));
            } else {
                return Err(page_fault);
            }
        }
        let capability_load = if csrs.y && csrs.xlen == Xlen::Rv64 && capability {
            if yrge {
                if entry & PTE_YR == 0 {
                    if entry & PTE_YRG == 0 {
                        CapabilityLoadPolicy::ClearTag
                    } else {
                        CapabilityLoadPolicy::Normal
                    }
                } else {
                    let status_bit = if user_page {
                        status::UYRG
                    } else {
                        status::SYRG
                    };
                    let pte_gen = entry & PTE_YRG != 0;
                    let status_gen = csrs.mstatus & status_bit != 0;
                    if pte_gen != status_gen {
                        CapabilityLoadPolicy::TrapIfTagged
                    } else {
                        CapabilityLoadPolicy::Normal
                    }
                }
            } else if entry & (PTE_Y | PTE_CW) == 0 {
                CapabilityLoadPolicy::ClearTag
            } else if entry & PTE_CW != 0
                && user_page
                && (entry & PTE_CRG != 0) != (csrs.mstatus & status::UYRG != 0)
            {
                CapabilityLoadPolicy::TrapIfTagged
            } else {
                CapabilityLoadPolicy::Normal
            }
        } else {
            CapabilityLoadPolicy::Normal
        };
        let offset_mask = (1u64 << (12 + index_bits * level)) - 1;
        let physical =
            ((page_number * sizes::PAGE_SIZE) & !offset_mask) | (virtual_address & offset_mask);
        return Ok(Translation {
            physical,
            capability_load,
        });
    }
}
