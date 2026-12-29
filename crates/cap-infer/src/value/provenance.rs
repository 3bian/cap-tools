// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;

use crate::length::NONE;
use crate::place::Insert;
use crate::text::ShortName;

use super::FROM_NOTHING;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Provenance {
    pub kind: u8,
    pub a: ShortName,
    pub b: ShortName,
    pub base: ShortName,
    pub param: u8,
    pub span: Span,
    pub insert: Insert,
}

impl Provenance {
    pub fn none() -> Provenance {
        Provenance {
            kind: FROM_NOTHING,
            a: ShortName::new(),
            b: ShortName::new(),
            base: ShortName::new(),
            param: NONE,
            span: Span::new(0, Position::new(), 0),
            insert: Insert::nowhere(),
        }
    }
}
