// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::window::arena::Arena;


use super::EDITS;
use super::EDIT_TEXT;
use super::EDIT_WIDTH;
use super::Edit;

pub struct Edits {
    pub(super) arena: Option<Arena>,
    pub count: usize,
}

impl Edits {
    pub fn clear(&mut self) {
        if let Some(a) = &mut self.arena {
            a.clear();
        }
        self.count = 0;
    }

    pub fn finish(&mut self) {
        if let Some(a) = &mut self.arena {
            a.free();
        }
        self.arena = None;
        self.count = 0;
    }

    pub fn get(&self, index: usize) -> Option<Edit> {
        let a = &self.arena?;
        let mut b = [0u8; EDIT_WIDTH];
        if a.get(index, &mut b) {
            Some(Edit::decode(&b))
        } else {
            None
        }
    }

    pub fn new() -> Edits {
        Edits {
            arena: Arena::new(EDIT_WIDTH, EDITS),
            count: 0,
        }
    }

    pub fn push(&mut self, start: u64, stop: u64, text: &[u8]) -> bool {
        if text.len() > EDIT_TEXT {
            return false;
        }
        let a = match &mut self.arena {
            Some(a) => a,
            None => return false,
        };
        let mut e = Edit {
            start,
            stop,
            text: [0; EDIT_TEXT],
            length: text.len(),
        };
        e.text[..text.len()].copy_from_slice(text);
        let mut b = [0u8; EDIT_WIDTH];
        e.encode(&mut b);
        if a.push(&b).is_none() {
            return false;
        }
        self.count = a.length();
        true
    }

    pub(super) fn set(&self, index: usize, e: &Edit) {
        if let Some(a) = &self.arena {
            let mut b = [0u8; EDIT_WIDTH];
            e.encode(&mut b);
            let _ = a.set(index, &b);
        }
    }

    pub fn sort(&mut self) {
        let mut a = 1;
        while a < self.count {
            let mut b = a;
            while b > 0 {
                let prev = match self.get(b - 1) {
                    Some(e) => e,
                    None => break,
                };
                let cur = match self.get(b) {
                    Some(e) => e,
                    None => break,
                };
                if prev.start > cur.start {
                    self.set(b - 1, &cur);
                    self.set(b, &prev);
                    b -= 1;
                } else {
                    break;
                }
            }
            a += 1;
        }
    }
}
