// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::tree::Short;

const PATH_MAX: usize = 1024;

#[derive(Clone, Copy)]
pub struct UnitPath {
    pub bytes: [u8; PATH_MAX],
    pub len: usize,
    pub compartment: Short,
    pub has_compartment: bool,
}

impl UnitPath {
    pub fn compartment_opt(&self) -> Option<Short> {
        if self.has_compartment {
            Some(self.compartment)
        } else {
            None
        }
    }

    pub fn empty() -> UnitPath {
        UnitPath {
            bytes: [0; PATH_MAX],
            len: 0,
            compartment: Short::empty(),
            has_compartment: false,
        }
    }

    pub fn from_slice(path: &[u8], comp: Option<Short>) -> Option<UnitPath> {
        if path.is_empty() || path.len() > PATH_MAX {
            return None;
        }
        let mut u = UnitPath::empty();
        u.bytes[..path.len()].copy_from_slice(path);
        u.len = path.len();
        if let Some(c) = comp {
            u.compartment = c;
            u.has_compartment = true;
        }
        Some(u)
    }

    pub fn path(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}
