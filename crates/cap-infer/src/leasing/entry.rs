// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::codec::NAME_WIDTH;
use crate::codec::put_name;
use crate::codec::take_name;
use crate::contract::PARAMS;
use crate::length::NONE;
use crate::text::Name;

use super::ENTRY_WIDTH;
use super::RAW;

#[derive(Clone, Copy)]
pub struct Entry {
    pub name: Name,
    pub lease: [u8; PARAMS],
    pub slice: [u8; PARAMS],
    pub slice_len: [u8; PARAMS],
    pub slice_called: [u8; PARAMS],
    pub proven: bool,
    pub taken: bool,
    pub from: usize,
    pub result: u8,
    pub initializes: u8,
    pub unread: u8,
    pub unproven_init: bool,
}

impl Entry {
    pub(super) fn decode(b: &[u8; ENTRY_WIDTH]) -> Entry {
        let mut e = Entry::empty();
        e.name = take_name(b, 0);
        let mut at = NAME_WIDTH;
        let mut i = 0;
        while i < PARAMS {
            e.lease[i] = b[at + i];
            e.slice[i] = b[at + PARAMS + i];
            e.slice_len[i] = b[at + PARAMS * 2 + i];
            e.slice_called[i] = b[at + PARAMS * 3 + i];
            i += 1;
        }
        at += PARAMS * 4;
        let flags = b[at];
        e.proven = flags & 1 != 0;
        e.taken = flags & 2 != 0;
        e.unproven_init = flags & 4 != 0;
        e.from = b[at + 1] as usize;
        e.result = b[at + 2];
        e.initializes = b[at + 3];
        e.unread = b[at + 4];
        e
    }

    pub(super) fn empty() -> Entry {
        Entry {
            name: Name::new(),
            lease: [RAW; PARAMS],
            slice: [RAW; PARAMS],
            slice_len: [NONE; PARAMS],
            slice_called: [0; PARAMS],
            proven: false,
            taken: false,
            from: PARAMS,
            result: RAW,
            initializes: 0,
            unread: 0,
            unproven_init: false,
        }
    }

    pub(super) fn encode(&self, b: &mut [u8; ENTRY_WIDTH]) {
        put_name(b, 0, &self.name);
        let mut at = NAME_WIDTH;
        let mut i = 0;
        while i < PARAMS {
            b[at + i] = self.lease[i];
            b[at + PARAMS + i] = self.slice[i];
            b[at + PARAMS * 2 + i] = self.slice_len[i];
            b[at + PARAMS * 3 + i] = self.slice_called[i];
            i += 1;
        }
        at += PARAMS * 4;
        b[at] = (self.proven as u8) | ((self.taken as u8) << 1) | ((self.unproven_init as u8) << 2);
        b[at + 1] = self.from as u8;
        b[at + 2] = self.result;
        b[at + 3] = self.initializes;
        b[at + 4] = self.unread;
    }

    pub fn leased(&self, i: usize) -> u8 {
        if i >= PARAMS || !self.proven || self.taken {
            return RAW;
        }
        self.lease[i]
    }

    pub fn sliced(&self, i: usize) -> u8 {
        if i >= PARAMS
            || !self.proven
            || self.taken
            || self.lease[i] != RAW
            || self.slice_called[i] == 0
        {
            return RAW;
        }
        self.slice[i]
    }
}
