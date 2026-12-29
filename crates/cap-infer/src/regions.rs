// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Tofte-Talpin store-effect lexical arena synthesis (`(with-region r0 ...)`)
//! and native CAP LISP bi-abductive candidate contract stub discovery tagged
//! `:assurance :bug-finding` (`RETRO-020`, `INF-011`, `INF-TST-005`, `INF-015`).

pub mod bi_abduction;
pub mod candidate_stub;
pub mod footprint_role;
pub mod region_alloc;
pub mod region_scope;
pub mod region_synth;
pub mod scope_info;
pub mod unwind_hazard;

pub use crate::regions::bi_abduction::BiAbduction;
pub use crate::regions::candidate_stub::CandidateStub;
pub use crate::regions::footprint_role::FootprintRole;
pub use crate::regions::region_alloc::RegionAlloc;
pub use crate::regions::region_scope::RegionScope;
pub use crate::regions::region_synth::RegionSynth;
pub use crate::regions::scope_info::ScopeInfo;
pub use crate::regions::unwind_hazard::UnwindHazard;
use crate::text::Name;

pub const MAX_REGION_ALLOCS: usize = 32;
pub const MAX_SCOPES: usize = 64;
pub const MAX_STUB_PARAMS: usize = 16;

const NO_ALLOC: usize = usize::MAX;
const NO_SCOPE: u32 = u32::MAX;

fn find_param(stub: &CandidateStub, name: &Name) -> Option<usize> {
    let mut i = 0;
    while i < stub.param_count {
        if stub.params[i] == *name {
            return Some(i);
        }
        i += 1;
    }
    None
}
