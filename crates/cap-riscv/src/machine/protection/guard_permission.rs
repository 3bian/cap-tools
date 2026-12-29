// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::machine::processor::AccessKind;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum GuardPermission {
    None,
    Read,
    ReadExecute,
}

impl GuardPermission {
    pub fn allows(self, access: AccessKind) -> bool {
        match self {
            GuardPermission::None => false,
            GuardPermission::Read => access == AccessKind::Load,
            GuardPermission::ReadExecute => {
                access == AccessKind::Load || access == AccessKind::Execute
            }
        }
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            GuardPermission::None => b"none",
            GuardPermission::Read => b"r",
            GuardPermission::ReadExecute => b"rx",
        }
    }
}
