// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::NllIssueKind;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NllIssue {
    pub kind: NllIssueKind,
    pub holder: crate::text::Name,
    pub origin_local: crate::text::Name,
    pub span: cap_common::lisp::span::Span,
}
