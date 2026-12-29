// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::field::Field;

use crate::codec::SHORT_NAME_WIDTH;
use crate::codec::put_short;
use crate::codec::take_short;
use crate::text::ShortName;

use super::Shape;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TypeInfo {
    pub shape: Shape,
    pub signed: bool,
    pub size: u64,
    pub element: ShortName,
    pub element_size: u64,
    pub element_pointer: bool,
    pub length: u64,
    pub one: bool,
    pub is_slice: bool,
}

impl TypeInfo {
    pub(super) fn integer(size: u64, signed: bool) -> TypeInfo {
        let mut t = TypeInfo::other();
        t.shape = Shape::Integer;
        t.size = size;
        t.signed = signed;
        t
    }

    pub fn is_integer(&self) -> bool {
        self.shape == Shape::Integer || self.shape == Shape::Uintcap
    }

    pub fn is_pointer(&self) -> bool {
        self.shape == Shape::Pointer
    }

    pub fn other() -> TypeInfo {
        TypeInfo {
            shape: Shape::Other,
            signed: false,
            size: 0,
            element: ShortName::new(),
            element_size: 0,
            element_pointer: false,
            length: 0,
            one: false,
            is_slice: false,
        }
    }

    pub fn put(&self, b: &mut [u8], at: usize) {
        put_short(b, at, &self.element);
        let at = at + SHORT_NAME_WIDTH;
        b[at] = self.shape.number();
        b[at + 1] = self.signed as u8;
        b[at + 2] = self.element_pointer as u8 | (self.one as u8) << 1 | (self.is_slice as u8) << 2;
        Field::put64(b, at + 3, self.size);
        Field::put64(b, at + 11, self.element_size);
        Field::put64(b, at + 19, self.length);
    }

    pub fn take(b: &[u8], at: usize) -> TypeInfo {
        let element = take_short(b, at);
        let at = at + SHORT_NAME_WIDTH;
        TypeInfo {
            shape: Shape::from_number(b[at]),
            signed: b[at + 1] != 0,
            element_pointer: b[at + 2] & 1 != 0,
            one: b[at + 2] & 2 != 0,
            is_slice: b[at + 2] & 4 != 0,
            size: Field::get64(b, at + 3),
            element_size: Field::get64(b, at + 11),
            length: Field::get64(b, at + 19),
            element,
        }
    }
}
