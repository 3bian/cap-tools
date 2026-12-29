// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::Capability;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Changed {
    pub exact: bool,
    pub capability: Capability,
}
