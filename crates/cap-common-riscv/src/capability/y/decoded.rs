// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::Permissions;
use super::PointerMode;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Decoded {
    pub permissions: Permissions,
    pub mode: PointerMode,
}
