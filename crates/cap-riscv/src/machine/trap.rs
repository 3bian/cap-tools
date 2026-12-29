// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod capability_exception;
pub mod debug_cause;
pub mod exception_cause;
pub mod interrupt_cause;
pub mod trap_cause;

pub use crate::machine::trap::capability_exception::CapabilityException;
pub use crate::machine::trap::debug_cause::DebugCause;
pub use crate::machine::trap::exception_cause::ExceptionCause;
pub use crate::machine::trap::interrupt_cause::InterruptCause;
pub use crate::machine::trap::trap_cause::TrapCause;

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
