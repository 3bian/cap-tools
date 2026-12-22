// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::safety::Safety;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Ignore {
    pub temporal: bool,
    pub spatial: bool,
    pub raii: bool,
}

impl Ignore {
    pub fn new() -> Ignore {
        Ignore {
            temporal: false,
            spatial: false,
            raii: false,
        }
    }

    pub fn parse(&mut self, flag: &[u8]) -> bool {
        if flag == b"--ignore-temporal" {
            self.temporal = true;
            true
        } else if flag == b"--ignore-spatial" {
            self.spatial = true;
            true
        } else if flag == b"--ignore-raii" {
            self.raii = true;
            true
        } else {
            false
        }
    }

    pub fn ignores(&self, safety: Safety) -> bool {
        match safety {
            Safety::Temporal => self.temporal,
            Safety::Spatial => self.spatial,
            Safety::Raii => self.raii,
        }
    }
}
