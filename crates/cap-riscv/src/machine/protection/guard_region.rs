// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::error::Error;
use crate::machine::processor::AccessKind;

use super::GuardPermission;
use super::guard_refused;
use super::parse_guard_number;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct GuardRegion {
    pub base: u64,
    pub size: u64,
    pub permission: GuardPermission,
}

impl GuardRegion {
    pub const BLANK: GuardRegion = GuardRegion {
        base: 0,
        size: 0,
        permission: GuardPermission::None,
    };

    pub fn allows(&self, address: u64, length: u64, access: AccessKind) -> bool {
        if self.size == 0 || length == 0 {
            return true;
        }
        let start = address as u128;
        let end = start + (length as u128);
        let guard_start = self.base as u128;
        let guard_end = guard_start + (self.size as u128);
        if start >= guard_end || end <= guard_start {
            return true;
        }
        self.permission.allows(access)
    }

    pub fn parse(spec: &[u8]) -> Result<GuardRegion, Error> {
        let mut parts: [&[u8]; 4] = [b""; 4];
        let mut count = 0;
        let mut start = 0;
        let mut index = 0;
        while index <= spec.len() {
            if index == spec.len() || spec[index] == b',' {
                if count >= 4 {
                    return Err(guard_refused(spec, b"too many fields"));
                }
                parts[count] = &spec[start..index];
                count += 1;
                start = index + 1;
            }
            index += 1;
        }
        if count != 2 && count != 3 {
            return Err(guard_refused(spec, b"expected ADDR,SIZE[,perm=none|r|rx]"));
        }
        let base = match parse_guard_number(parts[0]) {
            Some(value) => value,
            None => return Err(guard_refused(spec, b"invalid guard address")),
        };
        let size = match parse_guard_number(parts[1]) {
            Some(value) => value,
            None => return Err(guard_refused(spec, b"invalid guard size")),
        };
        if size == 0 {
            return Err(guard_refused(spec, b"guard size must be greater than zero"));
        }
        let permission = if count == 3 {
            let field = crate::size::trim(parts[2]);
            if !field.starts_with(b"perm=") {
                return Err(guard_refused(
                    spec,
                    b"expected perm=none, perm=r or perm=rx",
                ));
            }
            let value = &field[5..];
            if value == b"none" {
                GuardPermission::None
            } else if value == b"r" {
                GuardPermission::Read
            } else if value == b"rx" {
                GuardPermission::ReadExecute
            } else {
                return Err(guard_refused(
                    spec,
                    b"unknown guard perm; use none, r or rx",
                ));
            }
        } else {
            GuardPermission::None
        };
        Ok(GuardRegion {
            base,
            size,
            permission,
        })
    }
}
