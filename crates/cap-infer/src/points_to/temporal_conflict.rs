// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::span::Span;

use crate::text::Name;

use super::TemporalFallback;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TemporalConflict {
    pub loan: u16,
    pub invalidated_at_node: u32,
    pub live_use_node: u32,
    pub invalidated_span: Span,
    pub use_span: Span,
    pub alias_var: Name,
    pub fallback: TemporalFallback,
}
