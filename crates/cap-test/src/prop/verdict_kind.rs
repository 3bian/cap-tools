// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// Strict verification verdict taxonomy (`CTST-005`):
/// - `Proved`: exhaustive finite-state exploration finished with zero violations.
/// - `Bounded`: exploration stopped early at a state/depth limit (NEVER reported as `Proved`).
/// - `Sampled`: random/property sampling found no counterexample (NEVER reported as `Proved`).
/// - `Violated`: concrete counterexample / invariant / liveness / refinement failure found.
/// - `Unknown`: inconclusive / missing oracle.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VerdictKind {
    Proved,
    Bounded,
    Sampled,
    Violated,
    Unknown,
}

impl VerdictKind {
    pub fn as_bytes(self) -> &'static [u8] {
        match self {
            VerdictKind::Proved => b"proved",
            VerdictKind::Bounded => b"bounded",
            VerdictKind::Sampled => b"sampled",
            VerdictKind::Violated => b"violated",
            VerdictKind::Unknown => b"unknown",
        }
    }
}
