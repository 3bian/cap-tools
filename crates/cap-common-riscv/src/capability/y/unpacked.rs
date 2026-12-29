// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::Permissions;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Unpacked {
    pub permissions: Permissions,
    pub level: u64,
    pub software: u64,
}
