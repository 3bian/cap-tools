// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::RepairOracleKind;

#[derive(Clone, Copy)]
pub struct RepairCandidate {
    pub oracle: RepairOracleKind,
    pub cap_lisp_check_ok: bool,
    pub cap_infer_clean: bool,
    pub cap_kernel_verified: bool,
    pub kernel_axioms: u32,
    pub introduces_double_free: bool,
    pub introduces_uaf: bool,
    pub unwinds_panic_across_ffi: bool,
    pub claims_sound_absence_of_bugs: bool,
}
