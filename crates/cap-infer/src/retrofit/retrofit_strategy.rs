// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// Selected retrofitting pipeline strategy derived from the 4 orthogonal constraints (`RETRO-015`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RetrofitStrategy {
    /// Preserve external `__single` ABI with dependent bounds attributes (`:counted-by`, `:sized-by`).
    DependentBoundsAbiStable,
    /// Rewrite signatures and locals to checked views (`(slice T)` / `std::span` / `(own T)`).
    CheckedViewsRewrite,
    /// Zero-trap / zero-ABI-change sound verification (abstract interpretation / `cap-prove upgrade --erase-traps`).
    ZeroTrapSoundVerification,
    /// Zero-ABI bug-finding pass (`-Wlifetime-safety-permissive`, Infer:Pulse) - never claimed sound.
    BugFindingOnly,
}
