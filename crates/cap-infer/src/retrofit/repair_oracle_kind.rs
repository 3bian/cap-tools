// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// Oracle soundness classification for deallocation repair & neuro-symbolic lifting (`RETRO-018`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RepairOracleKind {
    SoundAbstractInterp,
    UnderApproxIsl,
    DynamicTestsOnly,
}
