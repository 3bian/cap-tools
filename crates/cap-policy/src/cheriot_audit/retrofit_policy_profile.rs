// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct RetrofitPolicyProfile {
    pub abi_stable: bool,
    pub allow_runtime_traps: bool,
    pub allow_signature_rewrites: bool,
    pub is_sound_mode: bool,
    pub assumes_iso_cpp_safety_profiles: bool,
    pub claims_soundness_from_bug_finder: bool,
}
