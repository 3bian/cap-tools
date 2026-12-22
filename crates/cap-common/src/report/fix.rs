// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::edit::Edit;
use super::place::Place;

pub const EDITS: usize = 8;
pub const TEXT: usize = 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Fix {
    pub edits: [Edit; EDITS],
    pub count: usize,
    pub text: [u8; TEXT],
    pub used: usize,
}

impl Fix {
    pub fn new() -> Fix {
        Fix {
            edits: [Edit::Delete(Place::Node(0)); EDITS],
            count: 0,
            text: [0; TEXT],
            used: 0,
        }
    }

    fn add(&mut self, edit: Edit) -> bool {
        if self.count == EDITS {
            return false;
        }
        self.edits[self.count] = edit;
        self.count += 1;
        true
    }

    fn keep(&mut self, text: &[u8]) -> Option<u32> {
        if self.used + text.len() > TEXT {
            return None;
        }
        let start = self.used;
        self.text[start..start + text.len()].copy_from_slice(text);
        self.used += text.len();
        Some(start as u32)
    }

    pub fn delete(&mut self, place: Place) -> bool {
        self.add(Edit::Delete(place))
    }

    pub fn insert(&mut self, place: Place, text: &[u8]) -> bool {
        if self.count == EDITS {
            return false;
        }
        match self.keep(text) {
            Some(start) => self.add(Edit::Insert(place, start, text.len() as u32)),
            None => false,
        }
    }

    pub fn replace(&mut self, place: Place, text: &[u8]) -> bool {
        if self.count == EDITS {
            return false;
        }
        match self.keep(text) {
            Some(start) => self.add(Edit::Replace(place, start, text.len() as u32)),
            None => false,
        }
    }

    pub fn add_contract(&mut self, place: Place, contract: &[u8]) -> bool {
        self.insert(place, contract)
    }

    pub fn add_attribute(&mut self, place: Place, attribute: &[u8]) -> bool {
        self.insert(place, attribute)
    }
}
