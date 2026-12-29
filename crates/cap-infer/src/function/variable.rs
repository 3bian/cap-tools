// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::length::NONE;
use crate::place::Insert;
use crate::text::Name;
use crate::types::TypeInfo;
use crate::value::Provenance;


#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Variable {
    pub name: Name,
    pub ty: TypeInfo,
    pub depth: u32,
    pub param: u8,
    pub nonneg: bool,
    pub insert: Insert,
    pub counted_param: u8,
    pub counted_constant: i64,
    pub counted: bool,
    pub zero_terminated: bool,
    pub counted_name: Name,
    pub provenance: Provenance,
    pub type_text: Name,
}

impl Variable {
    pub(super) fn new(name: Name, ty: TypeInfo, depth: u32) -> Variable {
        Variable {
            name,
            ty,
            depth,
            param: NONE,
            nonneg: false,
            insert: Insert::nowhere(),
            counted_param: NONE,
            counted_constant: 0,
            type_text: Name::new(),
            counted: false,
            zero_terminated: false,
            counted_name: Name::new(),
            provenance: Provenance::none(),
        }
    }
}
