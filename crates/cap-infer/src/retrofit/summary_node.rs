// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::EscapeState;
use super::SpatialClass;
use super::SummaryNodeKind;

#[derive(Clone, Copy)]
pub struct SummaryNode {
    pub kind: SummaryNodeKind,
    pub spatial: SpatialClass,
    pub escape: EscapeState,
    pub wild: bool,
    pub itype_boundary: bool,
    pub loc_line: u32,
}

impl SummaryNode {
    pub const fn new(kind: SummaryNodeKind, loc_line: u32) -> SummaryNode {
        SummaryNode {
            kind,
            spatial: SpatialClass::Unchecked,
            escape: EscapeState::NoEscape,
            wild: false,
            itype_boundary: false,
            loc_line,
        }
    }
}
