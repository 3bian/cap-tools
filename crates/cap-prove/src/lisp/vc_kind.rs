// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VcKind {
    Postcondition,
    NoTrap,
    Termination,
    Bounds,
    Invariant,
}
