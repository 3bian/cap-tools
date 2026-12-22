// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::emit::emit::Value;
use crate::shape::word::LocalName;
use crate::types::info::Ty;
use crate::types::key::Key;

pub const SCOPE: usize = 1024;
pub const SLOTS: usize = 2048;
pub const SLOT_NAME: usize = 80;

const NO_FLAG: u32 = u32::MAX;
const NO_SLOT: u32 = u32::MAX;

pub struct Scope {
    names: [LocalName; SCOPE],
    types: [Ty; SCOPE],
    slots: [u32; SCOPE],
    values: [Value; SCOPE],
    hidden: [bool; SCOPE],
    flags: [u32; SCOPE],
    count: usize,
    param_end: usize,
    floor: usize,
    issued: [[u8; SLOT_NAME]; SLOTS],
    issued_lengths: [u8; SLOTS],
    issued_count: usize,
}

impl Scope {
    pub fn new() -> Scope {
        Scope {
            names: [LocalName::empty(); SCOPE],
            types: [0; SCOPE],
            slots: [0; SCOPE],
            values: [Value::Unit; SCOPE],
            hidden: [false; SCOPE],
            flags: [NO_FLAG; SCOPE],
            count: 0,
            param_end: 0,
            floor: 0,
            issued: [[0; SLOT_NAME]; SLOTS],
            issued_lengths: [0; SLOTS],
            issued_count: 0,
        }
    }

    pub fn clear(&mut self) {
        self.count = 0;
        self.param_end = 0;
        self.floor = 0;
        self.issued_count = 0;
    }

    pub fn mark_params_end(&mut self) {
        self.param_end = self.count;
    }

    pub fn is_param_slot(&self, name: &[u8], ty: Ty) -> bool {
        let mut i = self.count;
        while i > self.floor {
            i -= 1;
            if !self.hidden[i] && self.names[i].get() == name {
                return i < self.param_end
                    && self.slots[i] != NO_SLOT
                    && self.types[i] == ty
                    && self.flags[i] == NO_FLAG;
            }
        }
        false
    }

    pub fn mark(&self) -> usize {
        self.count
    }

    pub fn leave(&mut self, mark: usize) {
        self.count = mark;
    }

    pub fn raise_floor(&mut self) -> usize {
        let old = self.floor;
        self.floor = self.count;
        old
    }

    pub fn set_floor(&mut self, floor: usize) {
        self.floor = floor;
    }

    fn taken(&self, name: &[u8]) -> bool {
        let mut i = 0;
        while i < self.issued_count {
            let l = self.issued_lengths[i] as usize;
            if &self.issued[i][..l] == name {
                return true;
            }
            i += 1;
        }
        false
    }

    fn issue(&mut self, name: &[u8]) -> Option<u32> {
        if self.issued_count == SLOTS || name.is_empty() || name.len() > crate::shape::word::LOCAL {
            return None;
        }
        let mut candidate = Key::new();
        candidate.put(name);
        let mut number = 1u32;
        while self.taken(candidate.get()) {
            number += 1;
            candidate = Key::new();
            candidate.put(name).put(b".").number(number as u128, false);
        }
        let text = candidate.get();
        let at = self.issued_count;
        self.issued[at][..text.len()].copy_from_slice(text);
        self.issued_lengths[at] = text.len() as u8;
        self.issued_count += 1;
        Some(at as u32)
    }

    fn slot_text(&self, index: u32, out: &mut Key) {
        let i = index as usize;
        out.put(&self.issued[i][..self.issued_lengths[i] as usize]);
    }

    pub fn reserve(&mut self, name: &[u8], slot: &mut Key) -> Option<u32> {
        if self.count == SCOPE {
            return None;
        }
        let index = self.issue(name)?;
        self.slot_text(index, slot);
        Some(index)
    }

    pub fn bind_reserved(&mut self, name: &[u8], ty: Ty, index: u32) -> bool {
        let word = match LocalName::new(name) {
            Some(w) => w,
            None => return false,
        };
        if self.count == SCOPE {
            return false;
        }
        self.names[self.count] = word;
        self.types[self.count] = ty;
        self.slots[self.count] = index;
        self.values[self.count] = Value::Unit;
        self.hidden[self.count] = false;
        self.flags[self.count] = NO_FLAG;
        self.count += 1;
        true
    }

    pub fn bind_value(&mut self, name: &[u8], ty: Ty, value: Value) -> bool {
        let word = match LocalName::new(name) {
            Some(w) => w,
            None => return false,
        };
        if self.count == SCOPE {
            return false;
        }
        self.names[self.count] = word;
        self.types[self.count] = ty;
        self.slots[self.count] = NO_SLOT;
        self.values[self.count] = value;
        self.hidden[self.count] = false;
        self.flags[self.count] = NO_FLAG;
        self.count += 1;
        true
    }

    pub fn bind(&mut self, name: &[u8], ty: Ty, slot: &mut Key) -> bool {
        let word = match LocalName::new(name) {
            Some(w) => w,
            None => return false,
        };
        if self.count == SCOPE {
            return false;
        }
        let index = match self.issue(name) {
            Some(i) => i,
            None => return false,
        };
        self.names[self.count] = word;
        self.types[self.count] = ty;
        self.slots[self.count] = index;
        self.values[self.count] = Value::Unit;
        self.hidden[self.count] = false;
        self.flags[self.count] = NO_FLAG;
        self.count += 1;
        self.slot_text(index, slot);
        true
    }

    pub fn set_last_flag(&mut self, index: u32) {
        if self.count > 0 {
            self.flags[self.count - 1] = index;
        }
    }

    pub fn bind_flag(&mut self, slot: &mut Key) -> bool {
        if self.count == 0 {
            return false;
        }
        match self.issue(b"drop") {
            Some(i) => {
                self.flags[self.count - 1] = i;
                self.slot_text(i, slot);
                true
            }
            None => false,
        }
    }

    pub fn flag(&self, i: usize, slot: &mut Key) -> bool {
        if i >= self.count || self.flags[i] == NO_FLAG {
            return false;
        }
        self.slot_text(self.flags[i], slot);
        true
    }

    pub fn find_flag(&self, name: &[u8], slot: &mut Key) -> bool {
        let mut i = self.count;
        while i > self.floor {
            i -= 1;
            if !self.hidden[i] && self.names[i].get() == name {
                return self.flag(i, slot);
            }
        }
        false
    }

    pub fn bind_hidden(&mut self, name: &[u8], ty: Ty, slot: &mut Key) -> bool {
        if !self.bind(name, ty, slot) {
            return false;
        }
        self.hidden[self.count - 1] = true;
        true
    }

    pub fn slot_name(&self, index: u32, slot: &mut Key) {
        self.slot_text(index, slot);
    }

    pub fn fresh(&mut self, name: &[u8], slot: &mut Key) -> bool {
        match self.issue(name) {
            Some(i) => {
                self.slot_text(i, slot);
                true
            }
            None => false,
        }
    }

    pub fn entry(&self, i: usize, slot: &mut Key) -> Option<Ty> {
        if i >= self.count || self.hidden[i] || self.slots[i] == NO_SLOT {
            return None;
        }
        self.slot_text(self.slots[i], slot);
        Some(self.types[i])
    }

    pub fn find_value(&self, name: &[u8]) -> Option<(Ty, Value)> {
        let mut i = self.count;
        while i > self.floor {
            i -= 1;
            if !self.hidden[i] && self.names[i].get() == name {
                if self.slots[i] == NO_SLOT {
                    return Some((self.types[i], self.values[i]));
                }
                return None;
            }
        }
        None
    }

    pub fn find_slot(&self, name: &[u8]) -> Option<(Ty, u32)> {
        let mut i = self.count;
        while i > self.floor {
            i -= 1;
            if !self.hidden[i] && self.names[i].get() == name {
                if self.slots[i] == NO_SLOT {
                    return None;
                }
                return Some((self.types[i], self.slots[i]));
            }
        }
        None
    }

    pub fn find(&self, name: &[u8], slot: &mut Key) -> Option<Ty> {
        let mut i = self.count;
        while i > self.floor {
            i -= 1;
            if !self.hidden[i] && self.names[i].get() == name {
                if self.slots[i] == NO_SLOT {
                    return None;
                }
                self.slot_text(self.slots[i], slot);
                return Some(self.types[i]);
            }
        }
        None
    }
}
