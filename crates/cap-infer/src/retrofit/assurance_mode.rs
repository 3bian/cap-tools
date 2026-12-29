// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// Assurance guarantee model (`RETRO-015` / `DEC-015`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AssuranceMode {
    /// Sound verification (zero false negatives: `cap-prove`/`cap-kernel`, Frama-C/Eva, Goblint, CSolve).
    Sound,
    /// Low-noise bug-finding (`-Wlifetime-safety-permissive`, Infer:Pulse).
    BugFinding,
}
