// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod kind;

use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;

use crate::length::NONE;
pub use crate::site::kind::Kind;
use crate::text::Name;
use crate::value::Provenance;

pub const NO_VAR: usize = usize::MAX;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Site {
    pub kind: Kind,
    pub name: Name,
    pub span: Span,
    pub param: u8,
    pub key: u8,
    pub size: Option<Span>,
    pub size_bytes: bool,
    pub last_free: Option<Span>,
    pub read: bool,
    pub written: bool,
    pub exposed: Provenance,
    pub var: usize,
}

impl Site {
    pub fn empty() -> Site {
        Site::new(Kind::Heap, Name::new(), Span::new(0, Position::new(), 0))
    }

    pub fn new(kind: Kind, name: Name, span: Span) -> Site {
        Site {
            kind,
            name,
            span,
            param: NONE,
            key: NONE,
            size: None,
            size_bytes: false,
            last_free: None,
            read: false,
            written: false,
            exposed: Provenance::none(),
            var: NO_VAR,
        }
    }
}
