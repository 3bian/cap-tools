// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::isa::Privilege;
use crate::machine::addresses as address;
use cap_common_riscv::capability::y::Capability as Y128;
use cap_common_riscv::capability::y::PointerMode;

use crate::machine::bus::Granule;
use crate::machine::processor::AccessKind;
use crate::machine::processor::DataAccess;
use crate::machine::processor::Processor;
use crate::machine::processor::RESERVATION_SHIFT;
use crate::machine::translation::CapabilityLoadPolicy;
use crate::machine::trap::ExceptionCause;
use crate::machine::trap::Trap;

const CAPABILITY_BYTES: u64 = 16;
const DEFAULT_DATA_CAPABILITY: u16 = 0x03f;
const LEGACY_DEFAULT_DATA_CAPABILITY: u16 = 0x416;
const MACHINE_THREAD_IDENTIFIER: u16 = 0x37f;
const MAXIMUM_INTERRUPT_CAUSE: u64 = 11;
const SUPERVISOR_THREAD_IDENTIFIER: u16 = 0x17f;
const USER_THREAD_IDENTIFIER: u16 = 0x07f;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum CsrOperation {
    Clear,
    Set,
    Write,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum CapabilityAccess {
    Read,
    ReadWrite,
    Write,
}

impl CapabilityAccess {
    fn exception(self) -> ExceptionCause {
        match self {
            CapabilityAccess::Read => ExceptionCause::CheriLoadAccess,
            CapabilityAccess::ReadWrite | CapabilityAccess::Write => {
                ExceptionCause::CheriStoreAccess
            }
        }
    }
}

impl Processor<'_> {
    pub fn capability_mode(&self) -> bool {
        self.hart.capability_mode()
    }

    pub fn capability_registers_enabled(&self) -> Result<(), Trap> {
        if self.hart.capability_registers_enabled() {
            Ok(())
        } else {
            Err(self.illegal())
        }
    }

    pub fn is_capability_csr(csr: u16) -> bool {
        if Processor::is_new_capability_csr(csr) {
            return true;
        }
        match csr {
            address::MTVEC
            | address::MSCRATCH
            | address::MEPC
            | address::STVEC
            | address::SSCRATCH
            | address::SEPC => true,
            _ => false,
        }
    }

    pub fn zyhybrid(&self) -> bool {
        self.hart.zyhybrid
    }

    pub fn jump_y(&mut self, target: u64, capability: Y128) -> Result<(), Trap> {
        self.jump(target)?;
        self.hart.y_registers.pcc = capability.set_address_checked(target, false);
        Ok(())
    }

    pub fn link_y(&self) -> Y128 {
        let result = self.pcc_y().set_address(self.next_pc);
        let link = result.capability;
        link.sealed()
    }

    pub fn load_y(&mut self, base: u32, offset: u64) -> Result<Y128, Trap> {
        self.load_y_with(base, offset, false)
    }

    pub fn load_reserved_y(&mut self, base: u32) -> Result<Y128, Trap> {
        self.load_y_with(base, 0, true)
    }

    pub fn pcc_y(&self) -> Y128 {
        let pcc = self.hart.y_registers.pcc;
        if pcc.address == self.hart.pc {
            return pcc;
        }
        pcc.set_address_checked(self.hart.pc, false)
    }

    pub fn read_y(&mut self, register: u32) -> Y128 {
        let granule = self.read_register_granule(register);
        Y128::from_parts(granule.tag, granule.metadata, granule.address)
    }

    pub fn set_pointer_mode(&mut self, mode: PointerMode) {
        let pcc = self.pcc_y();
        if pcc.mode() != mode {
            self.hart.y_registers.pcc = pcc.with_mode(mode);
        }
    }

    pub fn store_y(&mut self, base: u32, offset: u64, source: u32) -> Result<(), Trap> {
        let (authority, address) = self.authorise_y(base, offset, CapabilityAccess::Write)?;
        let value = self.stored_y(source, &authority);
        let physical = self
            .translate_capability(address, AccessKind::Store, value.tag)?
            .physical;
        self.check_protection(physical, CAPABILITY_BYTES, AccessKind::Store, address)?;
        if !self.bus.write_y(physical, value) {
            return Err(Trap::exception(ExceptionCause::StoreAccessFault, address));
        }
        Ok(())
    }

    pub fn store_conditional_y(&mut self, base: u32, source: u32) -> Result<bool, Trap> {
        let (authority, address) = self.authorise_y(base, 0, CapabilityAccess::Write)?;
        let value = self.stored_y(source, &authority);
        let physical = self
            .translate_capability(address, AccessKind::Store, value.tag)?
            .physical;
        self.check_protection(physical, CAPABILITY_BYTES, AccessKind::Store, address)?;
        let reserved = self.hart.reservation.take() == Some(physical >> RESERVATION_SHIFT);
        if !reserved {
            return Ok(false);
        }
        if !self.bus.write_y(physical, value) {
            return Err(Trap::exception(ExceptionCause::StoreAccessFault, address));
        }
        Ok(true)
    }

    pub fn swap_y(&mut self, base: u32, source: u32) -> Result<Y128, Trap> {
        let (authority, address) = self.authorise_y(base, 0, CapabilityAccess::ReadWrite)?;
        let value = self.stored_y(source, &authority);
        let translated = self.translate_capability(address, AccessKind::Store, value.tag)?;
        let physical = translated.physical;
        self.check_protection(physical, CAPABILITY_BYTES, AccessKind::Load, address)?;
        self.check_protection(physical, CAPABILITY_BYTES, AccessKind::Store, address)?;
        let loaded: Y128 = self
            .bus
            .read_y(physical)
            .ok_or(Trap::exception(ExceptionCause::StoreAccessFault, address))?;
        let loaded = Processor::apply_load_policy(
            Processor::loaded_y(loaded, &authority),
            &authority,
            translated.capability_load,
            address,
        )?;
        if !self.bus.write_y(physical, value) {
            return Err(Trap::exception(ExceptionCause::StoreAccessFault, address));
        }
        Ok(loaded)
    }

    pub fn write_y(&mut self, register: u32, capability: Y128) {
        self.write_register_granule(
            register,
            Granule {
                address: capability.address,
                metadata: capability.metadata,
                tag: capability.tag,
            },
        );
    }

    pub fn y_csr(
        &mut self,
        csr: u16,
        source: u32,
        destination: u32,
        operation: CsrOperation,
        immediate: bool,
    ) -> Result<(), Trap> {
        let write = operation == CsrOperation::Write || source != 0;
        let read = operation != CsrOperation::Write || destination != 0;
        let minimum = match (csr >> 8) & 3 {
            0 => Privilege::User,
            1 | 2 => Privilege::Supervisor,
            _ => Privilege::Machine,
        };
        if self.hart.privilege.bits() < minimum.bits() {
            return Err(self.illegal());
        }
        self.csr_access(csr, write)?;
        let current = match self.y_csr_read(csr) {
            Some(current) => current,
            None => return Err(self.illegal()),
        };
        let new_capability = Processor::is_new_capability_csr(csr);
        let wide = (self.capability_mode() || new_capability)
            && operation == CsrOperation::Write
            && !immediate;
        let value = if immediate {
            u64::from(source)
        } else {
            self.read(source)
        };
        let old = if read { current } else { Y128::null() };
        if write {
            if wide {
                let written = self.read_y(source);
                self.y_csr_write(csr, written.cleared_if(written.is_malformed()));
            } else {
                let address = match operation {
                    CsrOperation::Write => value,
                    CsrOperation::Set => current.address | value,
                    CsrOperation::Clear => current.address & !value,
                };
                self.y_csr_write_address(csr, address);
            }
        }
        if self.capability_mode() || new_capability {
            self.write_y(destination, old);
        } else {
            self.write(destination, old.address);
        }
        Ok(())
    }

    #[inline(never)]
    pub fn y_csr_access(&self, csr: u16, write: bool) -> Result<(), Trap> {
        let thread = match csr {
            MACHINE_THREAD_IDENTIFIER | SUPERVISOR_THREAD_IDENTIFIER | USER_THREAD_IDENTIFIER => {
                true
            }
            _ => false,
        };
        let needs_permission = if thread { write } else { (csr >> 8) & 3 != 0 };
        if needs_permission && !self.pcc_y().permissions().access_system_registers {
            return Err(self.illegal());
        }
        Ok(())
    }

    #[inline(never)]
    pub fn y_data_address(
        &mut self,
        base: u32,
        offset: u64,
        length: u64,
        access: DataAccess,
    ) -> Result<u64, Trap> {
        let (authority, address) = self.authority_y(base, offset)?;
        if authority.is_root() {
            return Ok(address);
        }
        let permitted = (!access.loads() || authority.permissions().read)
            && (!access.stores() || authority.permissions().write);
        if authority.tag
            && !authority.is_malformed()
            && !authority.is_sealed()
            && permitted
            && authority.in_bounds(address, length)
        {
            return Ok(address);
        }
        let cause = if access.stores() {
            ExceptionCause::CheriStoreAccess
        } else {
            ExceptionCause::CheriLoadAccess
        };
        Err(Trap::exception(cause, address))
    }

    pub fn y_return(&mut self, supervisor: bool) -> Result<u64, Trap> {
        if !self.pcc_y().permissions().access_system_registers {
            return Err(self.illegal());
        }
        let registers = &self.hart.y_registers;
        let epc = if supervisor {
            registers.sepc
        } else {
            registers.mepc
        };
        let aligned = epc.set_address_checked(self.aligned_pc(epc.address), true);
        self.hart.y_registers.pcc = aligned.unsealed();
        Ok(aligned.address)
    }

    fn aligned_pc(&self, address: u64) -> u64 {
        if self.compressed() {
            address & !1
        } else {
            address & !3
        }
    }

    fn authorise_y(
        &mut self,
        base: u32,
        offset: u64,
        access: CapabilityAccess,
    ) -> Result<(Y128, u64), Trap> {
        let (authority, address) = self.authority_y(base, offset)?;
        let permissions = authority.permissions();
        let permitted = match access {
            CapabilityAccess::Read => permissions.read,
            CapabilityAccess::ReadWrite => permissions.read && permissions.write,
            CapabilityAccess::Write => permissions.write,
        };
        if !authority.tag
            || authority.is_malformed()
            || authority.is_sealed()
            || !permitted
            || !authority.in_bounds(address, CAPABILITY_BYTES)
        {
            return Err(Trap::exception(access.exception(), address));
        }
        if !address.is_multiple_of(CAPABILITY_BYTES) {
            let fault = match access {
                CapabilityAccess::Read => ExceptionCause::LoadAccessFault,
                CapabilityAccess::ReadWrite | CapabilityAccess::Write => {
                    ExceptionCause::StoreAccessFault
                }
            };
            return Err(Trap::exception(fault, address));
        }
        Ok((authority, address))
    }

    fn authority_y(&mut self, base: u32, offset: u64) -> Result<(Y128, u64), Trap> {
        let result = if self.capability_mode() {
            if base == 0 {
                return Err(self.illegal());
            }
            let authority = self.read_y(base);
            (authority, authority.address.wrapping_add(offset))
        } else {
            (
                self.hart.y_registers.ddc,
                self.read(base).wrapping_add(offset),
            )
        };
        self.registers_valid()?;
        Ok(result)
    }

    fn is_new_capability_csr(csr: u16) -> bool {
        match csr {
            DEFAULT_DATA_CAPABILITY
            | LEGACY_DEFAULT_DATA_CAPABILITY
            | MACHINE_THREAD_IDENTIFIER
            | SUPERVISOR_THREAD_IDENTIFIER
            | USER_THREAD_IDENTIFIER => true,
            _ => false,
        }
    }

    fn load_y_with(&mut self, base: u32, offset: u64, reserve: bool) -> Result<Y128, Trap> {
        let (authority, address) = self.authorise_y(base, offset, CapabilityAccess::Read)?;
        let translated = self.translate_capability(address, AccessKind::Load, false)?;
        let physical = translated.physical;
        self.check_protection(physical, CAPABILITY_BYTES, AccessKind::Load, address)?;
        let loaded: Y128 = self
            .bus
            .read_y(physical)
            .ok_or(Trap::exception(ExceptionCause::LoadAccessFault, address))?;
        let loaded = Processor::apply_load_policy(
            Processor::loaded_y(loaded, &authority),
            &authority,
            translated.capability_load,
            address,
        )?;
        if reserve {
            self.hart.reservation = Some(physical >> RESERVATION_SHIFT);
        }
        Ok(loaded)
    }

    fn apply_load_policy(
        loaded: Y128,
        authority: &Y128,
        policy: CapabilityLoadPolicy,
        address: u64,
    ) -> Result<Y128, Trap> {
        if !authority.permissions().capability {
            return Ok(loaded);
        }
        match policy {
            CapabilityLoadPolicy::Normal => Ok(loaded),
            CapabilityLoadPolicy::ClearTag => Ok(loaded.cleared_if(true)),
            CapabilityLoadPolicy::TrapIfTagged => {
                if loaded.tag {
                    Err(Trap::exception(ExceptionCause::CheriLoadPageFault, address))
                } else {
                    Ok(loaded)
                }
            }
        }
    }

    fn loaded_y(loaded: Y128, authority: &Y128) -> Y128 {
        let authority_permissions = authority.permissions();
        let mut loaded = loaded.cleared_if(!authority_permissions.capability);
        if loaded.tag && !authority_permissions.load_global {
            loaded = loaded.with_level(0);
        }
        if loaded.permissions_malformed() {
            return loaded;
        }
        let unsealed = loaded.tag && !loaded.is_sealed();
        let clear_mutable = unsealed && !authority_permissions.load_mutable;
        let clear_global = unsealed && !authority_permissions.load_global;
        if clear_mutable || clear_global {
            let mut permissions = loaded.permissions();
            permissions.write &= !clear_mutable;
            permissions.load_mutable &= !clear_mutable;
            permissions.load_global &= !clear_global;
            loaded = loaded.with_permissions(permissions);
        }
        loaded
    }

    fn stored_y(&mut self, source: u32, authority: &Y128) -> Y128 {
        let permissions = authority.permissions();
        let value = self.read_y(source).cleared_if(!permissions.capability);
        value.cleared_if(!permissions.store_local && value.level() == 0)
    }

    fn trap_vector_checked(vector: Y128) -> Y128 {
        let target = if vector.address & 3 == 1 {
            (vector.address & !3).wrapping_add(4 * MAXIMUM_INTERRUPT_CAUSE)
        } else {
            vector.address & !3
        };
        let result = vector.set_address(target);
        let representable = result.exact;
        vector.cleared_if(!representable)
    }

    fn y_csr_read(&self, csr: u16) -> Option<Y128> {
        let registers = &self.hart.y_registers;
        let supervisor = self.hart.csrs.supervisor;
        match csr {
            address::MTVEC => Some(registers.mtvec),
            address::MSCRATCH => Some(registers.mscratch),
            address::MEPC => Some(self.epc_read(registers.mepc)),
            address::STVEC if supervisor => Some(registers.stvec),
            address::SSCRATCH if supervisor => Some(registers.sscratch),
            address::SEPC if supervisor => Some(self.epc_read(registers.sepc)),
            DEFAULT_DATA_CAPABILITY | LEGACY_DEFAULT_DATA_CAPABILITY if self.hart.zyhybrid => {
                Some(registers.ddc)
            }
            MACHINE_THREAD_IDENTIFIER => Some(registers.mtidc),
            SUPERVISOR_THREAD_IDENTIFIER if supervisor => Some(registers.stidc),
            USER_THREAD_IDENTIFIER => Some(registers.utidc),
            _ => None,
        }
    }

    fn epc_read(&self, epc: Y128) -> Y128 {
        epc.set_address_checked(self.aligned_pc(epc.address), true)
    }

    fn y_csr_or_null(&self, csr: u16) -> Y128 {
        match self.y_csr_read(csr) {
            Some(value) => value,
            None => Y128::null(),
        }
    }

    fn y_csr_store(&mut self, csr: u16, value: Y128) {
        let registers = &mut self.hart.y_registers;
        let csrs = &mut self.hart.csrs;
        match csr {
            address::MTVEC => {
                registers.mtvec = value;
                csrs.mtvec = value.address;
            }
            address::MSCRATCH => {
                registers.mscratch = value;
                csrs.mscratch = value.address;
            }
            address::MEPC => {
                registers.mepc = value;
                csrs.mepc = value.address;
            }
            address::STVEC => {
                registers.stvec = value;
                csrs.stvec = value.address;
            }
            address::SSCRATCH => {
                registers.sscratch = value;
                csrs.sscratch = value.address;
            }
            address::SEPC => {
                registers.sepc = value;
                csrs.sepc = value.address;
            }
            DEFAULT_DATA_CAPABILITY | LEGACY_DEFAULT_DATA_CAPABILITY => registers.ddc = value,
            MACHINE_THREAD_IDENTIFIER => registers.mtidc = value,
            SUPERVISOR_THREAD_IDENTIFIER => registers.stidc = value,
            _ => registers.utidc = value,
        }
        self.record.csr_writes.push((csr, value.address));
    }

    fn y_csr_write(&mut self, csr: u16, value: Y128) {
        let legal = match csr {
            address::MTVEC | address::STVEC => {
                let old = self.y_csr_or_null(csr);
                let mode = if value.address & 3 >= 2 {
                    old.address & 3
                } else {
                    value.address & 3
                };
                let moved = value.set_address_checked((value.address & !3) | mode, false);
                Processor::trap_vector_checked(moved)
            }
            address::MEPC | address::SEPC => {
                let address = if self.hart.csrs.compressed {
                    value.address & !1
                } else {
                    value.address & !3
                };
                value.set_address_checked(address, true)
            }
            _ => value,
        };
        self.y_csr_store(csr, legal);
    }

    fn y_csr_write_address(&mut self, csr: u16, address: u64) {
        let current = self.y_csr_or_null(csr);

        let current = match csr {
            address::MEPC => self.hart.y_registers.mepc,
            address::SEPC => self.hart.y_registers.sepc,
            _ => current,
        };
        let legal = match csr {
            address::MTVEC | address::STVEC => {
                let mode = if address & 3 >= 2 {
                    current.address & 3
                } else {
                    address & 3
                };
                Processor::trap_vector_checked(
                    current.set_address_checked((address & !3) | mode, false),
                )
            }
            address::MEPC | address::SEPC => {
                let address = if self.hart.csrs.compressed {
                    address & !1
                } else {
                    address & !3
                };
                current.set_address_checked(address, false)
            }
            _ => current.set_address_checked(address, false),
        };
        self.y_csr_store(csr, legal);
    }
}
