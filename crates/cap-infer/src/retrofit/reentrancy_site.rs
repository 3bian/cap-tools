// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct ReentrancySite {
    pub has_uncounted_record_member: bool,
    pub passes_unpinned_raw_arg_across_reentrant_call: bool,
    pub holds_unpinned_local_across_reentrant_call: bool,
    pub closure_captures_uncounted_ptr: bool,
    pub uses_borrowed_slice_view: bool,
    pub protected_by_cap_lease: bool,
    pub protected_by_cheri_hardware: bool,
    pub locally_pinned_with_protect: bool,
}
