// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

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
