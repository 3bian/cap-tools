// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::span::Span;

use crate::text::Name;

use super::OctVerdict;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct OctSiteResult {
    pub node: u32,
    pub span: Span,
    pub ptr: Name,
    pub verdict: OctVerdict,
}
