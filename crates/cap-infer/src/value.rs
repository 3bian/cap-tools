// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;

use crate::length::{Length, NONE};
use crate::place::Insert;
use crate::reason::Reason;
use crate::text::ShortName;

pub const FROM_NOTHING: u8 = 0;
pub const FROM_PARAM: u8 = 1;
pub const FROM_CALL: u8 = 2;
pub const FROM_FIELD: u8 = 3;
pub const FROM_CAST: u8 = 4;
pub const FROM_ELEMENT: u8 = 5;
pub const FROM_GLOBAL: u8 = 6;
pub const FROM_ASM: u8 = 7;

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

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Value {
    pub pointer: bool,
    pub mask: u32,
    pub must: u32,
    pub origin: u8,
    pub length: Length,
    pub behind: Length,
    pub element: ShortName,
    pub element_size: u64,
    pub element_pointer: bool,
    pub from: u8,
    pub fresh: u32,
    pub linear: Length,
    pub record: ShortName,
    pub var: u8,
    pub provenance: Provenance,
    pub extent: u8,
    pub extent_offset: Length,
    pub extent_epoch: u32,
    pub object: u8,
    pub zt: bool,
    pub byte_scaled: bool,
    pub zt_src: u8,
    pub zt_off: Length,
    pub null: bool,
}

impl Value {
    pub fn null() -> Value {
        let mut v = Value::none();
        v.pointer = true;
        v.null = true;
        v.length = Length::constant(0);
        v.behind = Length::constant(0);
        v
    }

    pub fn none() -> Value {
        Value {
            pointer: false,
            mask: 0,
            must: 0,
            origin: 0,
            length: Length::unknown(Reason::MissingBound),
            behind: Length::unknown(Reason::MissingBound),
            element: ShortName::new(),
            element_size: 0,
            element_pointer: false,
            from: NONE,
            fresh: 0,
            linear: Length::unknown(Reason::MissingBound),
            record: ShortName::new(),
            var: NONE,
            provenance: Provenance::none(),
            extent: NONE,
            extent_offset: Length::constant(0),
            extent_epoch: 0,
            object: NONE,
            zt: false,
            byte_scaled: false,
            zt_src: NONE,
            zt_off: Length::unknown(Reason::MissingBound),
            null: false,
        }
    }

    pub fn integer(linear: Length) -> Value {
        let mut v = Value::none();
        v.linear = linear;
        v
    }

    pub fn reaches(&self) -> bool {
        self.pointer || self.mask != 0
    }

    pub fn join(&self, other: &Value) -> Value {
        let mut v = *self;
        v.pointer = self.pointer || other.pointer;
        v.zt = self.zt && other.zt;
        v.null = self.null && other.null;
        v.mask = self.mask | other.mask;
        v.must = self.must & other.must;
        v.fresh = self.fresh | other.fresh;
        if v.origin == 0 {
            v.origin = other.origin;
        }
        if self.element != other.element {
            v.length = Length::unknown(Reason::MissingBound);
            v.behind = Length::unknown(Reason::MissingBound);
        } else {
            v.length = self.length.join(other.length);
            v.behind = self.behind.join(other.behind);
        }
        if self.from != other.from {
            v.from = NONE;
        }
        v.linear = self.linear.join(other.linear);
        if self.var != other.var {
            v.var = NONE;
        }
        if self.extent != other.extent
            || self.extent_offset != other.extent_offset
            || self.extent_epoch != other.extent_epoch
            || self.element != other.element
            || self.byte_scaled != other.byte_scaled
        {
            v.extent = NONE;
            v.extent_offset = Length::constant(0);
            v.byte_scaled = false;
        }
        if self.zt_src != other.zt_src || self.zt_off != other.zt_off {
            v.zt_src = NONE;
            v.zt_off = Length::unknown(Reason::MissingBound);
        }
        if self.object != other.object || v.extent == NONE {
            v.object = NONE;
        }
        if self.provenance.kind == FROM_NOTHING {
            v.provenance = other.provenance;
        }
        v
    }
}
