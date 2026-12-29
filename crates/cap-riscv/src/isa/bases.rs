// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::Xlen;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Bases {
    Both,
    Only32,
    Only64,
}

impl Bases {
    pub fn includes(&self, xlen: Xlen) -> bool {
        match (self, xlen) {
            (Bases::Both, _) | (Bases::Only32, Xlen::Rv32) | (Bases::Only64, Xlen::Rv64) => true,
            _ => false,
        }
    }
}
