// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::system::system::System;
use cap_lisp::emit::rules::Rules;

pub const FOLD: u32 = 1;
pub const DEAD_BRANCH: u32 = 2;
pub const DEAD_BINDING: u32 = 3;
pub const DEAD_AFTER_EXIT: u32 = 4;
pub const INLINE: u32 = 5;
pub const JUMP_TO_NEXT: u32 = 6;
pub const BRANCH_TO_NEXT: u32 = 7;
pub const BRANCH_OVER_JUMP: u32 = 8;
pub const COMBINE: u32 = 64;

pub const OWN: [&[u8]; 9] = [
    b"",
    b"fold-constant",
    b"dead-branch",
    b"dead-binding",
    b"dead-after-exit",
    b"inline",
    b"jump-to-next",
    b"branch-to-next",
    b"branch-over-jump",
];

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
