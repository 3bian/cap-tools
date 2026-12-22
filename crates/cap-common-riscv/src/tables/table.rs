// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::name::Name;
use super::status::Status;

pub const MODULES: usize = 4;
pub const VERSION: usize = 32;

pub const RV32: u8 = 1;
pub const RV64: u8 = 2;
pub const RV32E: u8 = 4;
pub const RV64Y: u8 = 8;
pub const RV32Y: u8 = 16;

#[derive(Clone, Copy)]
pub struct Table {
    pub name: Name,
    pub bases: u8,
    pub modules: [Name; MODULES],
    pub module_count: usize,
    pub status: Status,
    pub spec_version: [u8; VERSION],
    pub spec_version_length: usize,
    pub source: Name,
    pub first_import: usize,
    pub import_count: usize,
    pub first_row: usize,
    pub row_count: usize,
    pub alias_count: usize,
    pub usable: bool,
    pub counted: bool,
}

impl Table {
    pub const fn new() -> Table {
        Table {
            name: Name::empty(),
            bases: 0,
            modules: [Name::empty(); MODULES],
            module_count: 0,
            status: Status::Ratified,
            spec_version: [0; VERSION],
            spec_version_length: 0,
            source: Name::empty(),
            first_import: 0,
            import_count: 0,
            first_row: 0,
            row_count: 0,
            alias_count: 0,
            usable: false,
            counted: false,
        }
    }

    pub fn spec_version(&self) -> &[u8] {
        &self.spec_version[..self.spec_version_length]
    }

    pub fn version(&self) -> &[u8] {
        let v = self.spec_version();
        if v.len() > 6 && &v[v.len() - 6..] == b"-draft" {
            &v[..v.len() - 6]
        } else {
            v
        }
    }

    pub fn y(&self) -> bool {
        self.bases & (RV64Y | RV32Y) != 0
    }
}
