// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod y;

use crate::isa::Privilege;
use crate::isa::Xlen;
use crate::machine::addresses as address;
use crate::machine::arithmetic;
use crate::machine::bus::Bus;
use cap_common_riscv::capability::cheriot::Capability;

use crate::machine::bus::Granule;
use crate::machine::float::FloatFormat;
use crate::machine::float::RoundingMode;
use crate::machine::hart::Hart;
use crate::machine::hart::RetireRecord;
use crate::machine::status;
use crate::machine::translation;
use crate::machine::trap::CapabilityException;
use crate::machine::trap::DebugCause;
use crate::machine::trap::ExceptionCause;
use crate::machine::trap::Trap;
use crate::machine::trap::TrapCause;
use crate::machine::triggers::TriggerPayload;
use crate::protocol::sizes;

const ATOMIC_GRANULE: u64 = 16;
const CAPABILITY_SIZE: u64 = 8;
const CHERIOT_CONTROL: u16 = 0xbc0;
const CHERIOT_CONTROL_VALUE: u64 = 3;
const EMBEDDED_REGISTERS: usize = 16;
const IBEX_CPUCTRLSTS: u16 = 0x7c0;
const IBEX_SECURESEED: u16 = 0x7c1;
pub const RESERVATION_SHIFT: u32 = 3;
const STACK_HIGH_WATER: u16 = 0xbc1;
const STACK_HIGH_WATER_BASE: u16 = 0xbc2;

pub struct Processor<'machine> {
    pub bus: &'machine mut Bus,
    pub hart: &'machine mut Hart,
    pub invalid_register: bool,
    pub length: u64,
    pub next_pc: u64,
    pub record: &'machine mut RetireRecord,
    pub word: u32,
}

impl<'machine> Processor<'machine> {
    pub fn accrue(&mut self, flags: u64) {
        if self.invalid_register {
            return;
        }
        let csrs = &mut self.hart.csrs;
        csrs.accrue_float_flags(flags);
        let fcsr = csrs.fcsr;
        self.record.csr_writes.push((address::FFLAGS, fcsr & 0x1f));
        self.record.csr_writes.push((address::FCSR, fcsr));
    }

    pub fn atomic(
        &mut self,
        address: u64,
        length: u64,
        operation: Amo,
        b: u64,
    ) -> Result<u64, Trap> {
        self.registers_valid()?;
        let address = self.hart.xlen.unsigned(address);
        self.trigger_before(TriggerPayload::Address {
            address,
            load: true,
            store: true,
            width: length,
        })?;
        if !address.is_multiple_of(length)
            && address / ATOMIC_GRANULE != (address + length - 1) / ATOMIC_GRANULE
        {
            return Err(Trap::exception(ExceptionCause::StoreAccessFault, address));
        }
        let physical = self.translate(address, AccessKind::Store)?;
        let privilege = self.data_privilege();
        let protection = &self.hart.csrs.physical_memory_protection;
        if !self.bus.allows_guard(physical, length, AccessKind::Load)
            || !self.bus.allows_guard(physical, length, AccessKind::Store)
            || !protection.allows(physical, length, AccessKind::Load, privilege)
            || !protection.allows(physical, length, AccessKind::Store, privilege)
        {
            return Err(Trap::exception(ExceptionCause::StoreAccessFault, address));
        }
        let old = match self.bus.read(physical, length) {
            Some(old) => old,
            None => return Err(Trap::exception(ExceptionCause::StoreAccessFault, address)),
        };
        self.stack_high_water(physical);
        let new = operation.apply(length, old, b);
        if !self.bus.write(physical, length, new) {
            return Err(Trap::exception(ExceptionCause::StoreAccessFault, address));
        }
        self.trigger_after(TriggerPayload::AmoData {
            address,
            loaded: old,
            stored: Processor::width_mask(length) & new,
            width: length,
        });
        Ok(old)
    }

    pub fn breakpoint(&self) -> Trap {
        let privilege = self.hart.privilege;
        let breaks = match self.hart.csrs.debug.as_ref() {
            Some(debug) => debug.breaks_into_debug(privilege),
            None => false,
        };
        if breaks {
            return Trap {
                cause: TrapCause::Debug(DebugCause::Ebreak),
                value: 0,
            };
        }
        Trap::exception(ExceptionCause::Breakpoint, self.hart.pc)
    }

    pub fn capability_exception(&self, exception: CapabilityException, register: u32) -> Trap {
        Trap::exception(ExceptionCause::Cheri, exception.value(register))
    }

    pub fn check_float(&self) -> Result<(), Trap> {
        if self.hart.integer_floats {
            return Ok(());
        }
        if self.hart.float_format.is_none() || self.hart.csrs.mstatus & status::FS == 0 {
            return Err(self.illegal());
        }
        Ok(())
    }

    pub fn check_vector(&self) -> Result<(), Trap> {
        if !self.hart.vector || self.hart.csrs.mstatus & status::VS == 0 {
            return Err(self.illegal());
        }
        Ok(())
    }

    pub fn mark_vector_dirty(&mut self) {
        self.hart.csrs.mstatus |= status::VS;
    }

    pub fn compressed(&self) -> bool {
        self.hart.csrs.compressed
    }

    pub fn csr_access(&mut self, csr: u16, write: bool) -> Result<(), Trap> {
        if !self.hart.capabilities {
            if self.hart.y {
                return self.y_csr_access(csr, write);
            }
            return Ok(());
        }
        self.registers_valid()?;
        let read_only = csr >> 10 == 3 || csr == address::MTVEC || csr == address::MEPC;
        if self.csr_value(csr).is_none() || (write && read_only) {
            return Err(self.illegal());
        }
        let counter = match csr {
            0xb00 | 0xb02 | 0xb80 | 0xb82 | 0xc00 | 0xc01 | 0xc02 | 0xc80 | 0xc81 | 0xc82 => true,
            _ => false,
        };
        if !self.hart.capability_registers.pcc.access_system_registers && (write || !counter) {
            return Err(self.capability_exception(
                CapabilityException::AccessSystemRegisters,
                CapabilityException::PROGRAM_COUNTER,
            ));
        }
        Ok(())
    }

    pub fn csr_read(&mut self, csr: u16) -> Result<u64, Trap> {
        self.registers_valid()?;
        match self.csr_value(csr) {
            Some(value) => Ok(value),
            None => Err(self.illegal()),
        }
    }

    pub fn csr_write(&mut self, csr: u16, value: u64) -> Result<(), Trap> {
        self.registers_valid()?;
        if self.hart.capabilities {
            let registers = &mut self.hart.capability_registers;
            let legal = self.hart.xlen.unsigned(value) & !0xf;
            match csr {
                CHERIOT_CONTROL => {
                    self.record.csr_writes.push((csr, CHERIOT_CONTROL_VALUE));
                    return Ok(());
                }
                IBEX_CPUCTRLSTS => {
                    let stored = self.hart.xlen.unsigned(value) & 0xff;
                    registers.ibex_cpuctrlsts = stored;
                    self.record.csr_writes.push((csr, stored));
                    return Ok(());
                }
                IBEX_SECURESEED => {
                    let stored = self.hart.xlen.unsigned(value);
                    registers.ibex_secureseed = stored;
                    self.record.csr_writes.push((csr, stored));
                    return Ok(());
                }
                STACK_HIGH_WATER => {
                    registers.mshwm = legal;
                    self.record.csr_writes.push((csr, legal));
                    return Ok(());
                }
                STACK_HIGH_WATER_BASE => {
                    registers.mshwmb = legal;
                    self.record.csr_writes.push((csr, legal));
                    return Ok(());
                }
                address::MEPC | address::MTVEC => return Err(self.illegal()),
                _ => {}
            }
        }
        if !self.hart.csrs.write(csr, value, self.hart.privilege) {
            return Err(self.illegal());
        }
        let written = self
            .hart
            .csrs
            .read(csr, Privilege::Machine)
            .unwrap_or(value);
        self.record.csr_writes.push((csr, written));
        Ok(())
    }

    pub fn data_address(
        &mut self,
        base: u32,
        offset: u64,
        length: u64,
        access: DataAccess,
    ) -> Result<u64, Trap> {
        if !self.hart.capabilities {
            if self.hart.y {
                return self.y_data_address(base, offset, length, access);
            }
            let address = self.read(base).wrapping_add(offset);
            self.registers_valid()?;
            return Ok(address);
        }
        let authority = self.read_capability(base);
        self.registers_valid()?;
        let address = authority.address.wrapping_add(offset as u32);
        let failure = if !authority.tag {
            Some(CapabilityException::Tag)
        } else if authority.is_sealed() {
            Some(CapabilityException::Seal)
        } else if access.loads() && !authority.load {
            Some(CapabilityException::Load)
        } else if access.stores() && !authority.store {
            Some(CapabilityException::Store)
        } else if !authority.in_bounds(address, length) {
            Some(CapabilityException::Bounds)
        } else {
            None
        };
        match failure {
            Some(exception) => Err(self.capability_exception(exception, base)),
            None => Ok(u64::from(address)),
        }
    }

    pub fn environment_call(&self) -> Trap {
        let cause = match self.hart.privilege {
            Privilege::Machine => ExceptionCause::EnvironmentCallFromMachine,
            Privilege::Supervisor => ExceptionCause::EnvironmentCallFromSupervisor,
            Privilege::User => ExceptionCause::EnvironmentCallFromUser,
        };
        Trap::exception(cause, 0)
    }

    pub fn fence_virtual_memory(&mut self) -> Result<(), Trap> {
        let privilege = self.hart.privilege;
        if privilege == Privilege::User
            || (privilege == Privilege::Supervisor && self.hart.csrs.mstatus & status::TVM != 0)
        {
            return Err(self.illegal());
        }
        Ok(())
    }

    pub fn illegal(&self) -> Trap {
        Trap::illegal(self.word)
    }

    pub fn jump(&mut self, target: u64) -> Result<(), Trap> {
        let target = self.hart.xlen.unsigned(target);
        if !self.compressed() && target & 2 != 0 {
            return Err(Trap::exception(
                ExceptionCause::InstructionAddressMisaligned,
                target,
            ));
        }
        self.next_pc = target;
        Ok(())
    }

    pub fn jump_capability(&mut self, target: u64, capability: Capability) -> Result<(), Trap> {
        self.jump(target)?;
        self.hart.capability_registers.pcc = capability.unsealed();
        Ok(())
    }

    pub fn link_capability(&self) -> Capability {
        self.hart
            .capability_registers
            .pcc
            .set_address(self.next_pc as u32)
            .capability
    }

    pub fn load(&mut self, address: u64, length: u64) -> Result<u64, Trap> {
        self.registers_valid()?;
        let address = self.hart.xlen.unsigned(address);
        self.trigger_before(TriggerPayload::Address {
            address,
            load: true,
            store: false,
            width: length,
        })?;
        let data = self.load_bytes(address, length)?;
        self.trigger_after(TriggerPayload::LoadData {
            address,
            data,
            width: length,
        });
        Ok(data)
    }

    pub fn load_capability(&mut self, base: u32, offset: u64) -> Result<Capability, Trap> {
        let at = self.capability_access(base, offset, false, Access::Load)?;
        self.capability_read(at)
    }

    pub fn load_reserved_capability(&mut self, base: u32) -> Result<Capability, Trap> {
        let at = self.capability_access(base, 0, false, Access::Reserve)?;
        let loaded = self.capability_read(at)?;
        self.hart.reservation = Some(at.physical >> RESERVATION_SHIFT);
        Ok(loaded)
    }

    pub fn swap_capability(&mut self, base: u32, value: Capability) -> Result<Capability, Trap> {
        let at = self.capability_access(base, 0, value.tag, Access::Swap)?;
        let loaded = self.capability_read(at)?;
        self.capability_write(at, value)?;
        Ok(loaded)
    }

    fn capability_access(
        &mut self,
        base: u32,
        offset: u64,
        tag: bool,
        access: Access,
    ) -> Result<CapabilityAt, Trap> {
        let authority = self.read_capability(base);
        self.registers_valid()?;
        let address = authority.address.wrapping_add(offset as u32);
        let load = access != Access::Store && access != Access::Conditional;
        let store = access != Access::Load && access != Access::Reserve;
        let failure = if !authority.tag {
            Some(CapabilityException::Tag)
        } else if authority.is_sealed() {
            Some(CapabilityException::Seal)
        } else if load && !authority.load {
            Some(CapabilityException::Load)
        } else if store && !authority.store {
            Some(CapabilityException::Store)
        } else if store && !authority.load_store_capability && tag {
            Some(CapabilityException::StoreCapability)
        } else if !authority.in_bounds(address, CAPABILITY_SIZE) {
            Some(CapabilityException::Bounds)
        } else {
            None
        };
        if let Some(exception) = failure {
            return Err(self.capability_exception(exception, base));
        }
        let address = u64::from(address);
        if !address.is_multiple_of(CAPABILITY_SIZE) {
            let cause = match access {
                Access::Load => ExceptionCause::LoadAddressMisaligned,
                Access::Reserve => ExceptionCause::LoadAccessFault,
                Access::Store => ExceptionCause::StoreAddressMisaligned,
                Access::Conditional | Access::Swap => ExceptionCause::StoreAccessFault,
            };
            return Err(Trap::exception(cause, address));
        }
        let kind = if store {
            AccessKind::Store
        } else {
            AccessKind::Load
        };
        let physical = self.translate(address, kind)?;
        if load && store {
            let privilege = self.data_privilege();
            let protection = &self.hart.csrs.physical_memory_protection;
            if !self
                .bus
                .allows_guard(physical, CAPABILITY_SIZE, AccessKind::Load)
                || !self
                    .bus
                    .allows_guard(physical, CAPABILITY_SIZE, AccessKind::Store)
                || !protection.allows(physical, CAPABILITY_SIZE, AccessKind::Load, privilege)
                || !protection.allows(physical, CAPABILITY_SIZE, AccessKind::Store, privilege)
            {
                return Err(Trap::exception(ExceptionCause::StoreAccessFault, address));
            }
        } else {
            self.check_protection(physical, CAPABILITY_SIZE, kind, address)?;
        }
        let read_fault = if store {
            ExceptionCause::StoreAccessFault
        } else {
            ExceptionCause::LoadAccessFault
        };
        Ok(CapabilityAt {
            authority,
            address,
            physical,
            read_fault,
        })
    }

    fn capability_read(&mut self, at: CapabilityAt) -> Result<Capability, Trap> {
        let authority = at.authority;
        let mut loaded: Capability = self
            .bus
            .read_cheriot(at.physical)
            .ok_or(Trap::exception(at.read_fault, at.address))?;
        if !authority.load_store_capability {
            loaded.tag = false;
        }
        if loaded.tag && !authority.load_global {
            loaded.global = false;
            if !loaded.is_sealed() {
                loaded.load_global = false;
            }
        }
        if loaded.tag && !authority.load_mutable && !loaded.is_sealed() {
            loaded.store = false;
            loaded.load_mutable = false;
        }
        let sealing = loaded.seal || loaded.unseal || loaded.user0;
        if loaded.tag && !sealing && self.revoked(loaded.base() & !(CAPABILITY_SIZE - 1)) {
            loaded.tag = false;
        }
        Ok(loaded)
    }

    pub fn load_reserved(&mut self, address: u64, length: u64) -> Result<u64, Trap> {
        self.registers_valid()?;
        let address = self.hart.xlen.unsigned(address);
        self.trigger_before(TriggerPayload::Address {
            address,
            load: true,
            store: false,
            width: length,
        })?;
        if !address.is_multiple_of(length) {
            return Err(Trap::exception(ExceptionCause::LoadAccessFault, address));
        }
        let physical = self.translate(address, AccessKind::Load)?;
        self.check_protection(physical, length, AccessKind::Load, address)?;
        let value = self
            .bus
            .read(physical, length)
            .ok_or(Trap::exception(ExceptionCause::LoadAccessFault, address))?;
        self.hart.reservation = Some(physical >> RESERVATION_SHIFT);
        self.trigger_after(TriggerPayload::LoadData {
            address,
            data: value,
            width: length,
        });
        Ok(value)
    }

    pub fn new(
        bus: &'machine mut Bus,
        hart: &'machine mut Hart,
        record: &'machine mut RetireRecord,
        word: u32,
        length: u64,
    ) -> Processor<'machine> {
        record.reset();
        let next_pc = hart.xlen.unsigned(hart.pc.wrapping_add(length));
        Processor {
            bus,
            hart,
            invalid_register: false,
            length,
            next_pc,
            record,
            word,
        }
    }

    pub fn pc(&self) -> u64 {
        self.hart.pc
    }

    pub fn read(&mut self, register: u32) -> u64 {
        let register = register as usize & 31;
        if self.hart.embedded && register >= EMBEDDED_REGISTERS {
            self.invalid_register = true;
            return 0;
        }
        self.hart.registers[register]
    }

    pub fn read_capability(&mut self, register: u32) -> Capability {
        let granule = self.read_register_granule(register);
        Capability::from_parts(granule.tag, granule.metadata, granule.address)
    }

    pub fn read_register_granule(&mut self, register: u32) -> Granule {
        let register = register as usize & 31;
        let zero = Granule {
            address: 0,
            metadata: 0,
            tag: false,
        };
        if self.hart.embedded && register >= EMBEDDED_REGISTERS {
            self.invalid_register = true;
            return zero;
        }
        if register == 0 {
            return zero;
        }
        Granule {
            address: self.hart.registers[register],
            metadata: self.hart.metadata[register],
            tag: self.hart.tags & (1 << register) != 0,
        }
    }

    pub fn read_float(&mut self, register: u32, format: FloatFormat) -> u64 {
        if self.hart.integer_floats {
            return self.read_float_integer(register, format);
        }
        let value = self.read_float_bits(register);
        let width = self.hart.float_format.unwrap_or(format);
        let boxed = format.bits() < width.bits();
        if boxed && (value | format.mask()) & width.mask() != width.mask() {
            return format.canonical_nan();
        }
        value & format.mask()
    }

    pub fn read_float_bits(&self, register: u32) -> u64 {
        self.hart.float_registers[register as usize & 31]
    }

    pub fn registers_valid(&self) -> Result<(), Trap> {
        if self.invalid_register {
            Err(self.illegal())
        } else {
            Ok(())
        }
    }

    pub fn return_from_machine(&mut self) -> Result<(), Trap> {
        if self.hart.privilege != Privilege::Machine {
            return Err(self.illegal());
        }
        let y_target = if self.hart.y {
            Some(self.y_return(false)?)
        } else {
            None
        };
        if self.hart.capabilities && !self.hart.capability_registers.pcc.access_system_registers {
            return Err(self.capability_exception(
                CapabilityException::AccessSystemRegisters,
                CapabilityException::PROGRAM_COUNTER,
            ));
        }
        let csrs = &mut self.hart.csrs;
        let previous = Privilege::from_bits((csrs.mstatus & status::MPP) >> status::MPP_SHIFT)
            .unwrap_or(Privilege::Machine);
        let mut mstatus = csrs.mstatus & !(status::MIE | status::MPP);
        if csrs.mstatus & status::MPIE != 0 {
            mstatus |= status::MIE;
        }
        mstatus |= status::MPIE;
        let lowest = if csrs.user {
            Privilege::User
        } else {
            Privilege::Machine
        };
        mstatus |= lowest.bits() << status::MPP_SHIFT;
        if previous != Privilege::Machine {
            mstatus &= !status::MPRV;
        }
        csrs.mstatus = mstatus;
        if let Some(triggers) = csrs.triggers.as_mut() {
            triggers.return_from_machine();
        }
        let target = csrs.read(address::MEPC, Privilege::Machine).unwrap_or(0);
        self.hart.privilege = previous;
        if self.hart.capabilities {
            let mepcc = self.hart.capability_registers.mepcc;
            self.hart.capability_registers.pcc = mepcc;
            self.next_pc = u64::from(mepcc.address);
        } else {
            self.next_pc = y_target.unwrap_or(target);
        }
        Ok(())
    }

    pub fn return_from_supervisor(&mut self) -> Result<(), Trap> {
        let privilege = self.hart.privilege;
        if privilege == Privilege::User
            || !self.hart.csrs.supervisor
            || (privilege == Privilege::Supervisor && self.hart.csrs.mstatus & status::TSR != 0)
        {
            return Err(self.illegal());
        }
        let y_target = if self.hart.y {
            Some(self.y_return(true)?)
        } else {
            None
        };
        let csrs = &mut self.hart.csrs;
        let previous = if csrs.mstatus & status::SPP != 0 {
            Privilege::Supervisor
        } else {
            Privilege::User
        };
        let mut mstatus = csrs.mstatus & !(status::SIE | status::SPP | status::MPRV);
        if csrs.mstatus & status::SPIE != 0 {
            mstatus |= status::SIE;
        }
        mstatus |= status::SPIE;
        csrs.mstatus = mstatus;
        let target = csrs.read(address::SEPC, Privilege::Machine).unwrap_or(0);
        self.hart.privilege = previous;
        self.next_pc = y_target.unwrap_or(target);
        Ok(())
    }

    pub fn rounding_mode(&self, word: u32) -> Result<RoundingMode, Trap> {
        let bits = match u64::from((word >> 12) & 7) {
            RoundingMode::DYNAMIC => self.hart.csrs.rounding_mode(),
            bits => bits,
        };
        match RoundingMode::from_bits(bits) {
            Some(mode) => Ok(mode),
            None => Err(self.illegal()),
        }
    }

    pub fn set_interrupt_enable(&mut self, enabled: bool) {
        let csrs = &mut self.hart.csrs;
        csrs.mstatus = if enabled {
            csrs.mstatus | status::MIE
        } else {
            csrs.mstatus & !status::MIE
        };
        self.record
            .csr_writes
            .push((address::MSTATUS, self.hart.csrs.mstatus));
    }

    pub fn store(&mut self, address: u64, length: u64, value: u64) -> Result<(), Trap> {
        self.registers_valid()?;
        let address = self.hart.xlen.unsigned(address);
        self.trigger_before(TriggerPayload::Store {
            address,
            data: Processor::width_mask(length) & value,
            width: length,
        })?;
        self.store_bytes(address, length, value)
    }

    pub fn store_capability(
        &mut self,
        base: u32,
        offset: u64,
        value: Capability,
    ) -> Result<(), Trap> {
        let at = self.capability_access(base, offset, value.tag, Access::Store)?;
        self.capability_write(at, value)
    }

    pub fn store_conditional_capability(
        &mut self,
        base: u32,
        value: Capability,
    ) -> Result<bool, Trap> {
        let at = self.capability_access(base, 0, value.tag, Access::Conditional)?;
        if self.hart.reservation.take() != Some(at.physical >> RESERVATION_SHIFT) {
            return Ok(false);
        }
        self.capability_write(at, value)?;
        Ok(true)
    }

    fn capability_write(&mut self, at: CapabilityAt, value: Capability) -> Result<(), Trap> {
        let stored = value.cleared_if(!at.authority.store_local && !value.global);
        self.stack_high_water(at.physical);
        if !self.bus.write_cheriot(at.physical, stored) {
            return Err(Trap::exception(
                ExceptionCause::StoreAccessFault,
                at.address,
            ));
        }
        Ok(())
    }

    pub fn store_conditional(
        &mut self,
        address: u64,
        length: u64,
        value: u64,
    ) -> Result<bool, Trap> {
        self.registers_valid()?;
        let address = self.hart.xlen.unsigned(address);
        self.trigger_before(TriggerPayload::Store {
            address,
            data: Processor::width_mask(length) & value,
            width: length,
        })?;
        if !address.is_multiple_of(length) {
            return Err(Trap::exception(ExceptionCause::StoreAccessFault, address));
        }
        let physical = self.translate(address, AccessKind::Store)?;
        self.check_protection(physical, length, AccessKind::Store, address)?;
        let reserved = self.hart.reservation.take() == Some(physical >> RESERVATION_SHIFT);
        if !reserved {
            return Ok(false);
        }
        self.stack_high_water(physical);
        if !self.bus.write(physical, length, value) {
            return Err(Trap::exception(ExceptionCause::StoreAccessFault, address));
        }
        Ok(true)
    }

    pub fn wait_for_interrupt(&mut self) -> Result<(), Trap> {
        let privilege = self.hart.privilege;
        if privilege == Privilege::User
            || (privilege == Privilege::Supervisor && self.hart.csrs.mstatus & status::TW != 0)
        {
            return Err(self.illegal());
        }
        let now = self.hart.csrs.time();
        let stie = crate::machine::trap::InterruptCause::SupervisorTimer.bit();
        let mtie = crate::machine::trap::InterruptCause::MachineTimer.bit();
        let armed_stime = self.hart.csrs.supervisor
            && self.hart.csrs.mie & stie != 0
            && self.hart.csrs.stimecmp > now
            && self.hart.csrs.stimecmp < u64::MAX;
        let armed_mtime = self.hart.csrs.mie & mtie != 0 && self.bus.next_event.is_some();
        let until = if armed_stime {
            self.hart.csrs.stimecmp
        } else if armed_mtime {
            u64::MAX
        } else {
            now.saturating_add(sizes::MAXIMUM_WAIT_TIME)
        };
        self.hart.waiting_until = Some(until);
        Ok(())
    }

    pub fn write(&mut self, register: u32, value: u64) {
        let register = register as usize & 31;
        if self.hart.embedded && register >= EMBEDDED_REGISTERS {
            self.invalid_register = true;
            return;
        }
        if register == 0 || self.invalid_register {
            return;
        }
        let value = self.hart.xlen.normalize(value);
        self.hart.registers[register] = value;
        self.hart.metadata[register] = 0;
        self.hart.tags &= !(1 << register);
        if self.hart.capabilities || self.hart.y {
            self.record.register_capability = Some((0, false));
        }
        self.record.register_write = Some((register as u32, value));
    }

    pub fn write_capability(&mut self, register: u32, capability: Capability) {
        self.write_register_granule(
            register,
            Granule {
                address: u64::from(capability.address),
                metadata: capability.metadata(),
                tag: capability.tag,
            },
        );
    }

    pub fn write_register_granule(&mut self, register: u32, granule: Granule) {
        let register = register as usize & 31;
        if self.hart.embedded && register >= EMBEDDED_REGISTERS {
            self.invalid_register = true;
            return;
        }
        if register == 0 {
            return;
        }
        let address = granule.address;
        let metadata = granule.metadata;
        let tag = granule.tag;
        self.hart.registers[register] = self.hart.xlen.normalize(address);
        self.hart.metadata[register] = metadata;
        if tag {
            self.hart.tags |= 1 << register;
        } else {
            self.hart.tags &= !(1 << register);
        }
        self.record.register_capability = Some((metadata, tag));
        self.record.register_write = Some((register as u32, address));
    }

    pub fn write_float(&mut self, register: u32, value: u64, format: FloatFormat) {
        if self.invalid_register {
            return;
        }
        if self.hart.integer_floats {
            self.write_float_integer(register, value, format);
            return;
        }
        let width = self.hart.float_format.unwrap_or(format);
        let boxed = if format.bits() < width.bits() {
            value | (width.mask() & !format.mask())
        } else {
            value
        };
        self.hart.float_registers[register as usize & 31] = boxed;
        self.hart.csrs.mstatus |= status::FS;
        self.record.float_register_write = Some((register & 31, boxed));
    }

    pub fn xlen(&self) -> Xlen {
        self.hart.xlen
    }

    fn check_protection(
        &self,
        physical: u64,
        length: u64,
        access: AccessKind,
        address: u64,
    ) -> Result<(), Trap> {
        if self.bus.allows_guard(physical, length, access)
            && self.hart.csrs.physical_memory_protection.allows(
                physical,
                length,
                access,
                self.data_privilege(),
            )
        {
            Ok(())
        } else {
            Err(Trap::exception(access.access_fault(), address))
        }
    }

    fn crosses_page(address: u64, length: u64) -> bool {
        (address & (sizes::PAGE_SIZE - 1)) + length > sizes::PAGE_SIZE
    }

    fn csr_value(&self, csr: u16) -> Option<u64> {
        let registers = &self.hart.capability_registers;
        if !self.hart.capabilities {
            return self.hart.csrs.read(csr, self.hart.privilege);
        }
        match csr {
            address::MTVEC => Some(u64::from(registers.mtcc.address)),
            address::MEPC => Some(u64::from(registers.mepcc.address & !1)),
            CHERIOT_CONTROL => Some(CHERIOT_CONTROL_VALUE),
            IBEX_CPUCTRLSTS => Some(registers.ibex_cpuctrlsts),
            IBEX_SECURESEED => Some(registers.ibex_secureseed),
            STACK_HIGH_WATER => Some(registers.mshwm),
            STACK_HIGH_WATER_BASE => Some(registers.mshwmb),
            _ => self.hart.csrs.read(csr, self.hart.privilege),
        }
    }

    fn data_privilege(&self) -> Privilege {
        let csrs = &self.hart.csrs;
        if self.hart.privilege == Privilege::Machine && csrs.mstatus & status::MPRV != 0 {
            return Privilege::from_bits((csrs.mstatus & status::MPP) >> status::MPP_SHIFT)
                .unwrap_or(Privilege::Machine);
        }
        self.hart.privilege
    }

    fn load_bytes(&mut self, address: u64, length: u64) -> Result<u64, Trap> {
        if Processor::crosses_page(address, length) {
            let mut value = 0;
            let mut index = 0;
            while index < length {
                value |= self.load_bytes(address + index, 1)? << (8 * index);
                index += 1;
            }
            return Ok(value);
        }
        let physical = self.translate(address, AccessKind::Load)?;
        self.check_protection(physical, length, AccessKind::Load, address)?;
        self.bus
            .read(physical, length)
            .ok_or(Trap::exception(ExceptionCause::LoadAccessFault, address))
    }

    fn read_float_integer(&mut self, register: u32, format: FloatFormat) -> u64 {
        let register = register & 31;
        if format == FloatFormat::Double && self.hart.xlen == Xlen::Rv32 {
            if register & 1 == 1 {
                self.invalid_register = true;
                return 0;
            }
            if register == 0 {
                return 0;
            }
            let low = self.read(register) & 0xffff_ffff;
            let high = self.read(register + 1) & 0xffff_ffff;
            return (high << 32) | low;
        }
        self.read(register) & format.mask()
    }

    fn revoked(&self, granule: u64) -> bool {
        let ram_base = self.bus.memory.base;
        if granule < ram_base {
            return false;
        }
        let byte_address = self.bus.shadow_base + ((granule - ram_base) >> 6);
        if !self.bus.memory.contains(byte_address, 1) {
            return false;
        }
        (self.bus.memory.read(byte_address, 1) >> ((granule >> 3) & 7)) & 1 != 0
    }

    fn stack_high_water(&mut self, physical: u64) {
        if !self.hart.capabilities {
            return;
        }
        let registers = &mut self.hart.capability_registers;
        if physical >= registers.mshwmb && physical < registers.mshwm {
            registers.mshwm = physical & !0xf;
        }
    }

    fn store_bytes(&mut self, address: u64, length: u64, value: u64) -> Result<(), Trap> {
        if Processor::crosses_page(address, length) {
            let mut index = 0;
            while index < length {
                let physical = self.translate(address + index, AccessKind::Store)?;
                self.check_protection(physical, 1, AccessKind::Store, address + index)?;
                index += 1;
            }
            index = 0;
            while index < length {
                self.store_bytes(address + index, 1, value >> (8 * index))?;
                index += 1;
            }
            return Ok(());
        }
        let physical = self.translate(address, AccessKind::Store)?;
        self.check_protection(physical, length, AccessKind::Store, address)?;
        self.stack_high_water(physical);
        if !self.bus.write(physical, length, value) {
            return Err(Trap::exception(ExceptionCause::StoreAccessFault, address));
        }
        Ok(())
    }

    fn translate(&mut self, address: u64, access: AccessKind) -> Result<u64, Trap> {
        let privilege = self.data_privilege();
        translation::translate(self.bus, &self.hart.csrs, privilege, address, access)
    }

    fn translate_capability(
        &mut self,
        address: u64,
        access: AccessKind,
        store_tagged: bool,
    ) -> Result<translation::Translation, Trap> {
        let privilege = self.data_privilege();
        translation::translate_capability(
            self.bus,
            &self.hart.csrs,
            privilege,
            address,
            access,
            store_tagged,
        )
    }

    fn trigger_after(&mut self, payload: TriggerPayload) {
        if self.hart.csrs.triggers.is_none() {
            return;
        }
        let privilege = self.hart.privilege;
        let context = self.hart.csrs.trigger_context();
        if let Some(triggers) = self.hart.csrs.triggers.as_mut() {
            triggers.match_after(payload, privilege, context);
        }
    }

    fn trigger_before(&mut self, payload: TriggerPayload) -> Result<(), Trap> {
        if self.hart.csrs.triggers.is_none() {
            return Ok(());
        }
        let privilege = self.hart.privilege;
        let context = self.hart.csrs.trigger_context();
        let triggers = match self.hart.csrs.triggers.as_mut() {
            Some(triggers) => triggers,
            None => return Ok(()),
        };
        let firing = triggers.match_before(payload, privilege, context);
        if firing.is_empty() {
            return Ok(());
        }
        triggers.fire_before();
        self.hart.trigger_outputs |= firing.outputs;
        match firing.trap() {
            Some(trap) => Err(trap),
            None => Ok(()),
        }
    }

    fn width_mask(length: u64) -> u64 {
        if length >= 8 {
            u64::MAX
        } else {
            (1 << (8 * length)) - 1
        }
    }

    fn write_float_integer(&mut self, register: u32, value: u64, format: FloatFormat) {
        let register = register & 31;
        if format == FloatFormat::Double && self.hart.xlen == Xlen::Rv32 {
            if register & 1 == 1 {
                self.invalid_register = true;
                return;
            }
            if register != 0 {
                self.write(register, value & 0xffff_ffff);
                self.write(register + 1, value >> 32);
            }
            return;
        }
        self.write(register, arithmetic::sign_extend(value, format.bits()));
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum DataAccess {
    Load,
    LoadStore,
    Store,
}

impl DataAccess {
    pub fn loads(&self) -> bool {
        match self {
            DataAccess::Load | DataAccess::LoadStore => true,
            DataAccess::Store => false,
        }
    }

    pub fn stores(&self) -> bool {
        match self {
            DataAccess::LoadStore | DataAccess::Store => true,
            DataAccess::Load => false,
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Access {
    Load,
    Reserve,
    Store,
    Conditional,
    Swap,
}

#[derive(Clone, Copy)]
struct CapabilityAt {
    authority: Capability,
    address: u64,
    physical: u64,
    read_fault: ExceptionCause,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum AccessKind {
    Execute,
    Load,
    Store,
}

impl AccessKind {
    pub fn access_fault(&self) -> ExceptionCause {
        match self {
            AccessKind::Execute => ExceptionCause::InstructionAccessFault,
            AccessKind::Load => ExceptionCause::LoadAccessFault,
            AccessKind::Store => ExceptionCause::StoreAccessFault,
        }
    }

    pub fn misaligned(&self) -> ExceptionCause {
        match self {
            AccessKind::Execute => ExceptionCause::InstructionAddressMisaligned,
            AccessKind::Load => ExceptionCause::LoadAddressMisaligned,
            AccessKind::Store => ExceptionCause::StoreAddressMisaligned,
        }
    }

    pub fn page_fault(&self) -> ExceptionCause {
        match self {
            AccessKind::Execute => ExceptionCause::InstructionPageFault,
            AccessKind::Load => ExceptionCause::LoadPageFault,
            AccessKind::Store => ExceptionCause::StorePageFault,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Amo {
    Add,
    And,
    Max,
    Maxu,
    Min,
    Minu,
    Or,
    Swap,
    Xor,
}

impl Amo {
    pub fn apply(self, length: u64, old: u64, b: u64) -> u64 {
        let word = length == 4;
        let signed_less_or_equal = if word {
            old as i32 <= b as i32
        } else {
            old.cast_signed() <= b.cast_signed()
        };
        let unsigned_less_or_equal = if word {
            old as u32 <= b as u32
        } else {
            old <= b
        };
        match self {
            Amo::Add => old.wrapping_add(b),
            Amo::And => old & b,
            Amo::Or => old | b,
            Amo::Xor => old ^ b,
            Amo::Swap => b,
            Amo::Max => {
                if signed_less_or_equal {
                    b
                } else {
                    old
                }
            }
            Amo::Min => {
                if signed_less_or_equal {
                    old
                } else {
                    b
                }
            }
            Amo::Maxu => {
                if unsigned_less_or_equal {
                    b
                } else {
                    old
                }
            }
            Amo::Minu => {
                if unsigned_less_or_equal {
                    old
                } else {
                    b
                }
            }
        }
    }
}
