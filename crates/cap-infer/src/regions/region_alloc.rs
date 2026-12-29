// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::span::Span;

use crate::text::Name;

use super::RegionScope;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RegionAlloc {
    pub var: Name,
    pub alloc_node: u32,
    pub alloc_scope: u32,
    pub target_scope: RegionScope,
    pub region_id: u32,
    pub has_read_effect: bool,
    pub has_write_effect: bool,
    pub escapes_return: bool,
    pub escapes_global: bool,
    pub unwind_bypassed: bool,
    pub span: Span,
}
