// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::codec::NAME_WIDTH;
use crate::codec::put_i64;
use crate::codec::put_name;
use crate::codec::take_i64;
use crate::codec::take_name;
use crate::place::Insert;
use crate::text::Name;
use crate::types::TYPE_WIDTH;
use crate::types::TypeInfo;

use super::WIDTH;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Member {
    pub owner: Name,
    pub name: Name,
    pub ty: TypeInfo,
    pub counted_by: Name,
    pub counted_constant: i64,
    pub counted: bool,
    pub owned: bool,
    pub in_union: bool,
    pub capability: bool,
    pub capability_used: bool,
    pub lifetime: bool,
    pub lifetime_used: bool,
    pub zero_ended: bool,
    pub is_extern: bool,
    pub insert: Insert,
}

impl Member {
    pub(super) fn decode(b: &[u8; WIDTH]) -> Member {
        let mut at = NAME_WIDTH * 3;
        let ty = TypeInfo::take(b, at);
        at += TYPE_WIDTH;
        Member {
            owner: take_name(b, 0),
            name: take_name(b, NAME_WIDTH),
            counted_by: take_name(b, NAME_WIDTH * 2),
            ty,
            counted_constant: take_i64(b, at),
            counted: b[at + 8] != 0,
            owned: b[at + 9] & 1 != 0,
            in_union: b[at + 9] & 2 != 0,
            capability: b[at + 9] & 4 != 0,
            capability_used: b[at + 9] & 8 != 0,
            lifetime: b[at + 9] & 16 != 0,
            lifetime_used: b[at + 9] & 32 != 0,
            zero_ended: b[at + 9] & 64 != 0,
            is_extern: b[at + 9] & 128 != 0,
            insert: Insert::take(b, at + 10),
        }
    }

    pub(super) fn encode(&self, b: &mut [u8; WIDTH]) {
        put_name(b, 0, &self.owner);
        put_name(b, NAME_WIDTH, &self.name);
        put_name(b, NAME_WIDTH * 2, &self.counted_by);
        let mut at = NAME_WIDTH * 3;
        self.ty.put(b, at);
        at += TYPE_WIDTH;
        put_i64(b, at, self.counted_constant);
        b[at + 8] = self.counted as u8;
        b[at + 9] = self.owned as u8
            | (self.in_union as u8) << 1
            | (self.capability as u8) << 2
            | (self.capability_used as u8) << 3
            | (self.lifetime as u8) << 4
            | (self.lifetime_used as u8) << 5
            | (self.zero_ended as u8) << 6
            | (self.is_extern as u8) << 7;
        self.insert.put(b, at + 10);
    }

    pub(super) fn new(owner: Name, name: Name, ty: TypeInfo) -> Member {
        Member {
            owner,
            name,
            ty,
            counted_by: Name::new(),
            counted_constant: 0,
            counted: false,
            owned: false,
            in_union: false,
            capability: false,
            capability_used: false,
            lifetime: false,
            lifetime_used: false,
            zero_ended: false,
            is_extern: false,
            insert: Insert::nowhere(),
        }
    }
}
