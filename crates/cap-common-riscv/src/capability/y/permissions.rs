// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::Decoded;
use super::PERMISSION_RESERVED;
use super::PointerMode;
use super::Unpacked;
use super::bit_of;
use super::place;

#[derive(Clone, Copy, Eq, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Permissions {
    pub access_system_registers: bool,
    pub capability: bool,
    pub execute: bool,
    pub load_global: bool,
    pub load_mutable: bool,
    pub read: bool,
    pub store_local: bool,
    pub write: bool,
}

impl Permissions {
    pub fn decode(bits: u64) -> Option<Decoded> {
        let permissions = Permissions {
            access_system_registers: bit_of(bits, 5),
            capability: bit_of(bits, 1),
            execute: bit_of(bits, 4),
            load_global: bit_of(bits, 7),
            load_mutable: bit_of(bits, 6),
            read: bit_of(bits, 3),
            store_local: bit_of(bits, 8),
            write: bit_of(bits, 2),
        };
        let mode = if bit_of(bits, 0) {
            PointerMode::Integer
        } else {
            PointerMode::Capability
        };
        let valid = (!permissions.access_system_registers || permissions.execute)
            && (!permissions.capability || permissions.read || permissions.write)
            && (mode == PointerMode::Capability || permissions.execute)
            && (!permissions.store_local || (permissions.capability && permissions.write))
            && (!(permissions.load_global || permissions.load_mutable)
                || (permissions.capability && permissions.read));
        if valid {
            Some(Decoded { permissions, mode })
        } else {
            None
        }
    }

    pub fn encode(self, mode: PointerMode) -> u64 {
        place(self.store_local, 8)
            | place(self.load_global, 7)
            | place(self.load_mutable, 6)
            | place(self.access_system_registers, 5)
            | place(self.execute, 4)
            | place(self.read, 3)
            | place(self.write, 2)
            | place(self.capability, 1)
            | place(mode == PointerMode::Integer, 0)
    }

    pub fn legalized(self, mode: PointerMode) -> Decoded {
        let mut permissions = self;
        permissions.capability = permissions.capability && (permissions.read || permissions.write);
        permissions.load_global =
            permissions.load_global && permissions.capability && permissions.read;
        permissions.load_mutable =
            permissions.load_mutable && permissions.capability && permissions.read;
        permissions.store_local =
            permissions.store_local && permissions.capability && permissions.write;
        permissions.access_system_registers =
            permissions.access_system_registers && permissions.execute;
        let mode = if permissions.execute {
            mode
        } else {
            PointerMode::Capability
        };
        Decoded { permissions, mode }
    }

    pub fn none() -> Permissions {
        Permissions {
            access_system_registers: false,
            capability: false,
            execute: false,
            load_global: false,
            load_mutable: false,
            read: false,
            store_local: false,
            write: false,
        }
    }

    pub fn pack(self, level: u64, software: u64) -> u64 {
        PERMISSION_RESERVED
            | place(self.read, 18)
            | place(self.execute, 17)
            | place(self.access_system_registers, 16)
            | ((software & 0xf) << 6)
            | place(self.capability, 5)
            | ((level & 1) << 4)
            | place(self.store_local, 3)
            | place(self.load_global, 2)
            | place(self.load_mutable, 1)
            | place(self.write, 0)
    }

    pub fn unpack(bits: u64) -> Unpacked {
        Unpacked {
            permissions: Permissions {
                access_system_registers: bit_of(bits, 16),
                capability: bit_of(bits, 5),
                execute: bit_of(bits, 17),
                load_global: bit_of(bits, 2),
                load_mutable: bit_of(bits, 1),
                read: bit_of(bits, 18),
                store_local: bit_of(bits, 3),
                write: bit_of(bits, 0),
            },
            level: (bits >> 4) & 1,
            software: (bits >> 6) & 0xf,
        }
    }
}
