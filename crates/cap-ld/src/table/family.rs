// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Absolute,
    AddSubtract,
    Align,
    Branch,
    Call,
    Capability,
    Compartment,
    Dynamic,
    Got,
    High,
    Jump,
    Low,
    Marker,
    PcRelative,
    Set,
    ThreadPointer,
    Uleb,
}
