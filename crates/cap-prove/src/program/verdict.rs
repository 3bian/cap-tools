// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Verdict {
    pub tier: u8,
    pub proved: u32,
    pub manual: u32,
    pub validated: u32,
    pub unproved: u32,
    pub axioms: u32,
    pub kernel_rejected: u32,
    pub contract_errors: u32,
}

impl Verdict {
    pub fn compute_tier(&mut self, validated_mode: bool) {
        if self.unproved > 0 || self.kernel_rejected > 0 || self.contract_errors > 0 {
            self.tier = 0;
        } else if validated_mode && self.validated > 0 {
            self.tier = 3;
        } else if self.manual > 0 || self.axioms > 0 {
            self.tier = 2;
        } else if self.proved > 0 {
            self.tier = 1;
        } else {
            self.tier = 0;
        }
    }

    pub fn new() -> Verdict {
        Verdict {
            tier: 0,
            proved: 0,
            manual: 0,
            validated: 0,
            unproved: 0,
            axioms: 0,
            kernel_rejected: 0,
            contract_errors: 0,
        }
    }
}
