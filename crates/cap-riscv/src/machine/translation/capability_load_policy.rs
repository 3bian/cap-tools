// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum CapabilityLoadPolicy {
    Normal,
    ClearTag,
    TrapIfTagged,
}
