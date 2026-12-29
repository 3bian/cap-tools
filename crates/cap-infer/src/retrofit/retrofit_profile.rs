// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::AssuranceMode;
use super::RetrofitProfileError;
use super::RetrofitStrategy;

/// Four-constraint retrofit pipeline selector (`RETRO-015` / `DEC-015`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RetrofitProfile {
    pub abi_stable: bool,
    pub allow_runtime_traps: bool,
    pub allow_signature_rewrites: bool,
    pub assurance_mode: AssuranceMode,
    pub assumes_iso_cpp_safety_profiles: bool,
    pub claims_soundness_from_bug_finder: bool,
}

impl RetrofitProfile {
    pub fn validate(&self) -> Result<RetrofitStrategy, RetrofitProfileError> {
        if self.assumes_iso_cpp_safety_profiles {
            return Err(RetrofitProfileError::AssumesUnimplementedIsoCppProfiles);
        }
        if self.claims_soundness_from_bug_finder && self.assurance_mode == AssuranceMode::BugFinding
        {
            return Err(RetrofitProfileError::ConflatedSoundnessWithBugFinding);
        }
        if self.abi_stable && self.allow_signature_rewrites {
            return Err(RetrofitProfileError::AbiRewriteConflict);
        }
        if !self.allow_runtime_traps {
            return Ok(match self.assurance_mode {
                AssuranceMode::Sound => RetrofitStrategy::ZeroTrapSoundVerification,
                AssuranceMode::BugFinding => RetrofitStrategy::BugFindingOnly,
            });
        }
        if self.allow_signature_rewrites {
            Ok(RetrofitStrategy::CheckedViewsRewrite)
        } else {
            Ok(RetrofitStrategy::DependentBoundsAbiStable)
        }
    }
}
