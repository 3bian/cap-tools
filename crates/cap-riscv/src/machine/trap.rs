// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Trap {
    pub cause: TrapCause,
    pub value: u64,
}

impl Trap {
    pub fn exception(cause: ExceptionCause, value: u64) -> Trap {
        Trap {
            cause: TrapCause::Exception(cause),
            value,
        }
    }

    pub fn illegal(word: u32) -> Trap {
        Trap::exception(ExceptionCause::IllegalInstruction, u64::from(word))
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum TrapCause {
    Debug(DebugCause),
    Exception(ExceptionCause),
    Interrupt(InterruptCause),
}

impl TrapCause {
    pub fn code(&self) -> u64 {
        match self {
            TrapCause::Debug(cause) => cause.code(),
            TrapCause::Exception(cause) => cause.code(),
            TrapCause::Interrupt(cause) => cause.code(),
        }
    }

    pub fn is_interrupt(&self) -> bool {
        match self {
            TrapCause::Interrupt(_) => true,
            _ => false,
        }
    }

    pub fn name(&self) -> &'static [u8] {
        match self {
            TrapCause::Debug(cause) => cause.reason(),
            TrapCause::Exception(cause) => cause.name(),
            TrapCause::Interrupt(cause) => cause.name(),
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum ExceptionCause {
    Breakpoint,
    Cheri,
    CheriInstructionAccess,
    CheriLoadAccess,
    CheriLoadPageFault,
    CheriStoreAccess,
    CheriStorePageFault,
    EnvironmentCallFromMachine,
    EnvironmentCallFromSupervisor,
    EnvironmentCallFromUser,
    IllegalInstruction,
    InstructionAccessFault,
    InstructionAddressMisaligned,
    InstructionPageFault,
    LoadAccessFault,
    LoadAddressMisaligned,
    LoadPageFault,
    StoreAccessFault,
    StoreAddressMisaligned,
    StorePageFault,
}

impl ExceptionCause {
    pub fn code(&self) -> u64 {
        match self {
            ExceptionCause::Breakpoint => 3,
            ExceptionCause::Cheri => 28,
            ExceptionCause::CheriInstructionAccess => 32,
            ExceptionCause::CheriLoadAccess => 33,
            ExceptionCause::CheriLoadPageFault => 35,
            ExceptionCause::CheriStoreAccess => 34,
            ExceptionCause::CheriStorePageFault => 36,
            ExceptionCause::EnvironmentCallFromMachine => 11,
            ExceptionCause::EnvironmentCallFromSupervisor => 9,
            ExceptionCause::EnvironmentCallFromUser => 8,
            ExceptionCause::IllegalInstruction => 2,
            ExceptionCause::InstructionAccessFault => 1,
            ExceptionCause::InstructionAddressMisaligned => 0,
            ExceptionCause::InstructionPageFault => 12,
            ExceptionCause::LoadAccessFault => 5,
            ExceptionCause::LoadAddressMisaligned => 4,
            ExceptionCause::LoadPageFault => 13,
            ExceptionCause::StoreAccessFault => 7,
            ExceptionCause::StoreAddressMisaligned => 6,
            ExceptionCause::StorePageFault => 15,
        }
    }

    pub fn name(&self) -> &'static [u8] {
        match self {
            ExceptionCause::Breakpoint => b"breakpoint",
            ExceptionCause::Cheri => b"cheri",
            ExceptionCause::CheriInstructionAccess => b"cheri-instruction-access",
            ExceptionCause::CheriLoadAccess => b"cheri-load-access",
            ExceptionCause::CheriLoadPageFault => b"cheri-load-page-fault",
            ExceptionCause::CheriStoreAccess => b"cheri-store-access",
            ExceptionCause::CheriStorePageFault => b"cheri-store-page-fault",
            ExceptionCause::EnvironmentCallFromMachine => b"environment-call-from-machine",
            ExceptionCause::EnvironmentCallFromSupervisor => b"environment-call-from-supervisor",
            ExceptionCause::EnvironmentCallFromUser => b"environment-call-from-user",
            ExceptionCause::IllegalInstruction => b"illegal-instruction",
            ExceptionCause::InstructionAccessFault => b"instruction-access-fault",
            ExceptionCause::InstructionAddressMisaligned => b"instruction-address-misaligned",
            ExceptionCause::InstructionPageFault => b"instruction-page-fault",
            ExceptionCause::LoadAccessFault => b"load-access-fault",
            ExceptionCause::LoadAddressMisaligned => b"load-address-misaligned",
            ExceptionCause::LoadPageFault => b"load-page-fault",
            ExceptionCause::StoreAccessFault => b"store-access-fault",
            ExceptionCause::StoreAddressMisaligned => b"store-address-misaligned",
            ExceptionCause::StorePageFault => b"store-page-fault",
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum InterruptCause {
    MachineExternal,
    MachineSoftware,
    MachineTimer,
    SupervisorExternal,
    SupervisorSoftware,
    SupervisorTimer,
}

impl InterruptCause {
    pub const PRIORITY: [InterruptCause; 6] = [
        InterruptCause::MachineExternal,
        InterruptCause::MachineSoftware,
        InterruptCause::MachineTimer,
        InterruptCause::SupervisorExternal,
        InterruptCause::SupervisorSoftware,
        InterruptCause::SupervisorTimer,
    ];

    pub fn bit(&self) -> u64 {
        1 << self.code()
    }

    pub fn code(&self) -> u64 {
        match self {
            InterruptCause::MachineExternal => 11,
            InterruptCause::MachineSoftware => 3,
            InterruptCause::MachineTimer => 7,
            InterruptCause::SupervisorExternal => 9,
            InterruptCause::SupervisorSoftware => 1,
            InterruptCause::SupervisorTimer => 5,
        }
    }

    pub fn name(&self) -> &'static [u8] {
        match self {
            InterruptCause::MachineExternal => b"machine-external",
            InterruptCause::MachineSoftware => b"machine-software",
            InterruptCause::MachineTimer => b"machine-timer",
            InterruptCause::SupervisorExternal => b"supervisor-external",
            InterruptCause::SupervisorSoftware => b"supervisor-software",
            InterruptCause::SupervisorTimer => b"supervisor-timer",
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum DebugCause {
    Ebreak,
    Group,
    HaltRequest,
    Step,
    Trigger,
}

impl DebugCause {
    pub fn code(self) -> u64 {
        match self {
            DebugCause::Ebreak => 1,
            DebugCause::Trigger => 2,
            DebugCause::HaltRequest => 3,
            DebugCause::Step => 4,
            DebugCause::Group => 6,
        }
    }

    pub fn reason(self) -> &'static [u8] {
        match self {
            DebugCause::Ebreak => b"ebreak",
            DebugCause::Group => b"group",
            DebugCause::HaltRequest => b"request",
            DebugCause::Step => b"step",
            DebugCause::Trigger => b"trigger",
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum CapabilityException {
    AccessSystemRegisters,
    Bounds,
    Execute,
    Global,
    Invoke,
    Load,
    LoadCapability,
    Seal,
    SetCompartmentIdentifier,
    Store,
    StoreCapability,
    Tag,
    Type,
    UnalignedBase,
    UserDefined,
}

impl CapabilityException {
    pub const CAUSE: u64 = 28;
    pub const PROGRAM_COUNTER: u32 = 32;

    pub fn code(&self) -> u64 {
        match self {
            CapabilityException::AccessSystemRegisters => 0b11000,
            CapabilityException::Bounds => 0b00001,
            CapabilityException::Execute => 0b10001,
            CapabilityException::Global => 0b10000,
            CapabilityException::Invoke => 0b11001,
            CapabilityException::Load => 0b10010,
            CapabilityException::LoadCapability => 0b10100,
            CapabilityException::Seal => 0b00011,
            CapabilityException::SetCompartmentIdentifier => 0b11100,
            CapabilityException::Store => 0b10011,
            CapabilityException::StoreCapability => 0b10101,
            CapabilityException::Tag => 0b00010,
            CapabilityException::Type => 0b00100,
            CapabilityException::UnalignedBase => 0b01011,
            CapabilityException::UserDefined => 0b01000,
        }
    }

    pub fn value(&self, register: u32) -> u64 {
        (u64::from(register) << 5) | self.code()
    }
}
