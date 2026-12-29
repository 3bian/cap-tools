// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ObligationKind {
    TrapUnreachable,
    ReturnMatches,
    ReturnNoWrap,
    UnsignedNonNeg,
    NarrowRange,
    CapBounds,
    CutInvariant,
    CalleePre,
    ReturnValue,
}
