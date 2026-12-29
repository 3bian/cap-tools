// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::span::Span;

use crate::text::Name;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LiftCandidate {
    pub var: Name,
    pub span: Span,
    pub post_dominated_cleanup: bool,
    pub escapes: bool,
    pub can_lift_own: bool,
}
