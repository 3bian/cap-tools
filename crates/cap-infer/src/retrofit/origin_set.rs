// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::LifetimeMode;
use super::Loan;
use super::LoanIssue;
use super::MAX_LOANS;

/// OriginSet tracks active loans for a pointer/reference variable (capped at `MAX_LOANS`).
/// Note: nested double-indirection (`int**`) and per-array-element tracking are approximated
/// conservatively at the aggregate container origin (documented per `INF-007`/`RETRO-007`).
pub struct OriginSet {
    pub loans: [Loan; MAX_LOANS],
    pub count: usize,
}

impl OriginSet {
    pub fn add(&mut self, loan: Loan) -> Option<usize> {
        if self.count >= MAX_LOANS {
            return None;
        }
        let idx = self.count;
        self.loans[idx] = loan;
        self.count += 1;
        Some(idx)
    }

    pub fn check_use(&self, mode: LifetimeMode) -> Result<(), LoanIssue> {
        let mut i = 0;
        while i < self.count {
            let l = self.loans[i];
            if l.active {
                if l.definitely_dead {
                    return Err(if l.destroyed {
                        LoanIssue::UseAfterDestructor
                    } else {
                        LoanIssue::DanglingUse
                    });
                }
                if mode == LifetimeMode::Strict && !l.opaque_external {
                    if l.moved {
                        return Err(LoanIssue::UseAfterMove);
                    }
                    if l.container_mutated {
                        return Err(LoanIssue::ContainerInvalidated);
                    }
                    if l.destroyed {
                        return Err(LoanIssue::UseAfterDestructor);
                    }
                    if l.maybe_invalidated {
                        return Err(LoanIssue::DanglingUse);
                    }
                }
            }
            i += 1;
        }
        Ok(())
    }

    pub fn mark_container_mutated(&mut self, owner: u8) {
        let mut i = 0;
        while i < self.count {
            if self.loans[i].owner == owner {
                self.loans[i].container_mutated = true;
                self.loans[i].maybe_invalidated = true;
            }
            i += 1;
        }
    }

    pub fn mark_destroyed(&mut self, owner: u8, definite: bool) {
        let mut i = 0;
        while i < self.count {
            if self.loans[i].owner == owner {
                self.loans[i].destroyed = true;
                self.loans[i].maybe_invalidated = true;
                if definite {
                    self.loans[i].definitely_dead = true;
                }
            }
            i += 1;
        }
    }

    pub fn mark_moved(&mut self, owner: u8) {
        let mut i = 0;
        while i < self.count {
            if self.loans[i].owner == owner {
                self.loans[i].moved = true;
                self.loans[i].maybe_invalidated = true;
            }
            i += 1;
        }
    }

    pub fn new() -> OriginSet {
        OriginSet {
            loans: [Loan::new(0); MAX_LOANS],
            count: 0,
        }
    }
}
