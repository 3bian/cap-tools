// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::Level;
use super::NAME;

#[derive(Clone, Copy)]
pub struct Rule {
    pub name: [u8; NAME],
    pub name_length: usize,
    pub code: [u8; 4],
    pub level: Level,
    pub keep: u64,
    pub has_keep: bool,
    pub fix: bool,
    pub check: bool,
    pub rust: bool,
    pub checked: bool,
    pub table: &'static [u8],
    pub body: usize,
}

impl Rule {
    pub fn name(&self) -> &[u8] {
        &self.name[..self.name_length]
    }

    pub fn statements(&self) -> &'static [u8] {
        &self.table[self.body..]
    }
}
