// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_query::problem::Problem;

use super::PATH;

pub struct Path {
    pub(super) bytes: [u8; PATH],
    pub(super) length: usize,
}

impl Path {
    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn of(parts: &[&[u8]]) -> Result<Path, Problem> {
        let mut p = Path {
            bytes: [0; PATH],
            length: 0,
        };
        let mut i = 0;
        while i < parts.len() {
            let s = parts[i];
            if p.length + s.len() > PATH {
                return Err(Problem::new(b"Q001", &[b"path too long"]));
            }
            p.bytes[p.length..p.length + s.len()].copy_from_slice(s);
            p.length += s.len();
            i += 1;
        }
        Ok(p)
    }
}
