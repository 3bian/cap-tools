// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::span::Span;

use crate::text::ShortName;

use super::ConcurrencyIssueKind;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ConcurrencyIssue {
    pub kind: ConcurrencyIssueKind,
    pub function: ShortName,
    pub subject: ShortName,
    pub other: ShortName,
    pub span: Span,
}
