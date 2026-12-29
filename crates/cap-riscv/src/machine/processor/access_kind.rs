// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::machine::trap::ExceptionCause;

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
