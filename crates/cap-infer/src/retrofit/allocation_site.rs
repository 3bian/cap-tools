// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct AllocationSite {
    pub escapes_function: bool,
    pub shared_across_owners: bool,
    pub cyclic_back_edge: bool,
    pub is_gsl_owner_template_alias: bool,
    pub is_unverifiable_void_ptr: bool,
    pub loc_line: u32,
}
