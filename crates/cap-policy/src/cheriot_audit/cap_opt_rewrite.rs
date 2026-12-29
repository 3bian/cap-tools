// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct CapOptRewrite {
    pub synthesizes_inttoptr: bool,
    pub mixes_allocation_provenance: bool,
    pub copy_width_bytes: u32,
    pub is_capability_copy: bool,
    pub before_base: u64,
    pub before_top: u64,
    pub before_perms: u32,
    pub after_base: u64,
    pub after_top: u64,
    pub after_perms: u32,
    pub after_tag_preserved: bool,
}
