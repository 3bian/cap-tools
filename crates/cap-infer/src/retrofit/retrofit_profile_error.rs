// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RetrofitProfileError {
    /// ISO C++ Safety Profiles missed C++26 (WG21 discontinued Safe C++, Oct 2026 ballot stalled).
    AssumesUnimplementedIsoCppProfiles,
    /// Bug-finding passes MUST NOT be reported as sound zero-false-negative verification.
    ConflatedSoundnessWithBugFinding,
    /// External ABI stability forbids rewriting public signatures to wide spans/fat pointers.
    AbiRewriteConflict,
}
