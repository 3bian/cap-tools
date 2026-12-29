// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::check::MAX_HYPS;

use super::obligation_kind::ObligationKind;

#[derive(Clone, Copy)]
pub struct PathObligation {
    pub kind: ObligationKind,
    pub hyps: [u16; MAX_HYPS],
    pub hyp_count: usize,
    pub goal: u16,
}
