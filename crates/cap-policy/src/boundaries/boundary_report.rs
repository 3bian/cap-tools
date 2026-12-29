// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::MAX_FINDINGS;
use super::boundary_finding::BoundaryFinding;

pub struct BoundaryReport {
    pub findings: [BoundaryFinding; MAX_FINDINGS],
    pub count: usize,
}

impl BoundaryReport {
    pub fn new() -> BoundaryReport {
        BoundaryReport {
            findings: [BoundaryFinding::empty(); MAX_FINDINGS],
            count: 0,
        }
    }

    pub(super) fn push(&mut self, f: BoundaryFinding) {
        if self.count < MAX_FINDINGS {
            self.findings[self.count] = f;
            self.count += 1;
        }
    }
}
