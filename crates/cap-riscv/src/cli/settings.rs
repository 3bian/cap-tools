// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::Page;

pub struct Settings {
    pub(super) bytes: [u8; 4096],
    pub(super) ends: [usize; 128],
    pub(super) count: usize,
}

impl Settings {
    pub fn add(&mut self, text: &[u8]) {
        self.add_parts(&[text]);
    }

    pub fn add_parts(&mut self, parts: &[&[u8]]) {
        let start = if self.count == 0 {
            0
        } else {
            self.ends[self.count - 1]
        };
        let mut length = 0;
        let mut index = 0;
        while index < parts.len() {
            length += parts[index].len();
            index += 1;
        }
        if self.count >= self.ends.len() || start + length > self.bytes.len() {
            return;
        }
        let mut at = start;
        let mut index = 0;
        while index < parts.len() {
            let part = parts[index];
            self.bytes[at..at + part.len()].copy_from_slice(part);
            at += part.len();
            index += 1;
        }
        self.ends[self.count] = at;
        self.count += 1;
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn get(&self, index: usize) -> &[u8] {
        if index >= self.count {
            return b"";
        }
        let start = if index == 0 { 0 } else { self.ends[index - 1] };
        &self.bytes[start..self.ends[index]]
    }

    pub fn joined(&self) -> Page {
        let mut page = Page::new();
        let mut index = 0;
        while index < self.count {
            if index > 0 {
                page.byte(b' ');
            }
            page.add(self.get(index));
            index += 1;
        }
        page
    }

    pub fn new() -> Settings {
        Settings {
            bytes: [0; 4096],
            ends: [0; 128],
            count: 0,
        }
    }
}
