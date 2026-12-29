// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Allocator,
    Loader,
    Ordinary,
    Scheduler,
    SoftwareRevoker,
    Switcher,
    TokenLibrary,
}

impl Role {
    pub(super) fn of(keyword: &[u8]) -> Option<Role> {
        match keyword {
            b":scheduler" => Some(Role::Scheduler),
            b":allocator" => Some(Role::Allocator),
            b":token-library" => Some(Role::TokenLibrary),
            b":software-revoker" => Some(Role::SoftwareRevoker),
            b":switcher" => Some(Role::Switcher),
            b":loader" => Some(Role::Loader),
            _ => None,
        }
    }

    pub(super) fn sections(self) -> Option<(&'static [u8], &'static [u8])> {
        match self {
            Role::Scheduler => Some((b"scheduler_code", b".scheduler_globals")),
            Role::Allocator => Some((b"allocator_code", b".allocator_globals")),
            Role::TokenLibrary => Some((b"token_library_code", b"")),
            Role::SoftwareRevoker => Some((b"software_revoker_code", b".software_revoker_globals")),
            _ => None,
        }
    }
}
