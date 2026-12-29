// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::NAME;
use super::check::Check;
use super::encoding::Encoding;
use super::family::Family;
use super::kind::Kind;
use super::op::Op;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub present: bool,
    pub number: u32,
    pub kind: Kind,
    pub(super) name: [u8; NAME],
    pub(super) name_length: usize,
    pub family: Family,
    pub encoding: Encoding,
    pub op: Op,
    pub check: Check,
    pub bits: u32,
    pub even: bool,
    pub label: bool,
}

impl Row {
    pub fn name(&self) -> &[u8] {
        &self.name[..self.name_length]
    }

    pub const fn new() -> Row {
        Row {
            present: false,
            number: 0,
            kind: Kind::Marker,
            name: [0; NAME],
            name_length: 0,
            family: Family::Marker,
            encoding: Encoding::None,
            op: Op::Set,
            check: Check::None,
            bits: 0,
            even: false,
            label: false,
        }
    }
}
