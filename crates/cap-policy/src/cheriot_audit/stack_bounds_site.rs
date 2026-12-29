// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct StackBoundsSite {
    pub escapes: bool,
    pub dynamic_index: bool,
    pub subobject_safe_field_addr: bool,
    pub write_before_read: bool,
    pub entry_block_dominates_init: bool,
    pub bounds_elided: bool,
}
