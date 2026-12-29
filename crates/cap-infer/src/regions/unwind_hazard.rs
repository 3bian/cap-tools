// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::span::Span;

use crate::text::Name;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct UnwindHazard {
    pub unwind_node: u32,
    pub span: Span,
    pub target_name: Name,
    pub bypasses_region: bool,
    pub bypasses_drop: bool,
}
