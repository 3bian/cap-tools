// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::finding::Finding;
use crate::reason::Reason;
use crate::safety::Safety;
use crate::text::Name;
use crate::verdict::Verdict;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub name: Name,
    pub node: u64,
    pub temporal: Verdict,
    pub spatial: Verdict,
    pub raii: Verdict,
    pub temporal_reason: Option<Reason>,
    pub spatial_reason: Option<Reason>,
    pub raii_reason: Option<Reason>,
    pub wrap_temporal: bool,
    pub wrap_spatial: bool,
    pub wrap_raii: bool,
}

impl Region {
    pub fn reason(&self, safety: Safety) -> Option<Reason> {
        match safety {
            Safety::Temporal => self.temporal_reason,
            Safety::Spatial => self.spatial_reason,
            Safety::Raii => self.raii_reason,
        }
    }

    pub(super) fn take(&mut self, f: &Finding, v: Verdict) {
        let (verdict, reason) = match f.safety {
            Safety::Temporal => (&mut self.temporal, &mut self.temporal_reason),
            Safety::Spatial => (&mut self.spatial, &mut self.spatial_reason),
            Safety::Raii => (&mut self.raii, &mut self.raii_reason),
        };
        *verdict = verdict.worst(v);
        if reason.is_none() && v == Verdict::Unproven {
            *reason = f.reason;
        }
    }

    pub fn verdict(&self, safety: Safety) -> Verdict {
        match safety {
            Safety::Temporal => self.temporal,
            Safety::Spatial => self.spatial,
            Safety::Raii => self.raii,
        }
    }
}
