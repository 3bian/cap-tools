// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// Quarantine directive classification for ABI opt-out & file-wide pragma decomposition (`RETRO-004` / task `1.5`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum QuarantineKind {
    None,
    AbiAssumeUnsafeIndexable,
    FileWideAllowUnsafeBuffers,
    SiteLevelUnsafeTodo,
}
