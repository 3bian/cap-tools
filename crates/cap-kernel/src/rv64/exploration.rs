// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::check::{MAX_HYPS, Reject};

use super::MAX_PATHS;
use super::obligation_kind::ObligationKind;
use super::path_obligation::PathObligation;
use super::state::PathState;

pub struct Exploration {
    pub obligations: [PathObligation; MAX_PATHS * 2],
    pub count: usize,
    pub paths_explored: usize,
}

impl Exploration {
    pub fn new() -> Exploration {
        Exploration {
            obligations: [PathObligation {
                kind: ObligationKind::ReturnMatches,
                hyps: [0u16; MAX_HYPS],
                hyp_count: 0,
                goal: 0,
            }; MAX_PATHS * 2],
            count: 0,
            paths_explored: 0,
        }
    }

    pub(super) fn push(&mut self, kind: ObligationKind, state: &PathState, goal: u16) -> Result<(), Reject> {
        if self.count >= self.obligations.len() {
            return Err(Reject::CapacityExceeded);
        }
        self.obligations[self.count] = PathObligation {
            kind,
            hyps: state.hyps,
            hyp_count: state.hyp_count,
            goal,
        };
        self.count += 1;
        Ok(())
    }
}
