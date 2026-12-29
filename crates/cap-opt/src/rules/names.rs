// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::system::system::System;
use cap_lisp::emit::rules::Rules;

use super::{COMBINE, OWN};

pub struct Names {
    pub rules: Option<Rules>,
}

impl Names {
    pub fn name(
        &mut self,
        system: &mut System,
        rule: u32,
        out: &mut [u8; 64],
    ) -> Result<usize, Error> {
        if rule < COMBINE {
            let n = OWN[rule as usize];
            out[..n.len()].copy_from_slice(n);
            return Ok(n.len());
        }
        match &mut self.rules {
            Some(r) => {
                let row = r.rule(system, rule - COMBINE)?;
                let n = row.name.get();
                out[..n.len()].copy_from_slice(n);
                Ok(n.len())
            }
            None => Ok(0),
        }
    }

    pub fn table(&self, rule: u32) -> &'static [u8] {
        if rule < COMBINE { b"opt" } else { b"combine" }
    }
}
