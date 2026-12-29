// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::DebugCause;
use super::ExceptionCause;
use super::InterruptCause;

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
