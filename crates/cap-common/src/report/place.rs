// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::lisp::span::Span;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Node(u64),
    Span(Span),
}
