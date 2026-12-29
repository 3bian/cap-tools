// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// Polonius-inspired lifetime analysis mode (`INF-007`, `RETRO-007`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LifetimeMode {
    /// Permissive (`Must`): only flags definite UAF/dangling uses; opaque external loans allowed.
    Permissive,
    /// Strict (`May`): flags possible dangling/invalidated uses, use-after-move,
    /// container invalidation, and destructor-use hazards.
    Strict,
}
