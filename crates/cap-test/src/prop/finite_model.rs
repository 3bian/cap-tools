// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::MAX_EDGES;

/// Finite-state model for exhaustive exploration, liveness, conformance, refinement,
/// linearizability, and fail-first mutation gates (`CTST-005`).
#[derive(Clone, Copy)]
pub struct FiniteModel {
    pub initial: u32,
    /// Transition function: `(state, out_nexts) -> count`
    pub step: fn(u32, &mut [u32; MAX_EDGES]) -> usize,
    /// State safety invariant (must hold in every reachable state).
    pub invariant: fn(u32) -> bool,
    /// Whether terminal states with zero outgoing transitions are permitted.
    pub allow_terminal: bool,
}
