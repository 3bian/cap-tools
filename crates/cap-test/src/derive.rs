// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod deriver;
pub mod items;
pub mod plan;
pub mod samples;
pub mod text;

pub use crate::derive::deriver::Deriver;
pub use crate::derive::items::Items;
pub use crate::derive::plan::Plan;
pub use crate::derive::samples::Samples;
pub use crate::derive::text::Text;
use crate::ebnf::{Grammar, NONE};

pub const POOL: usize = 262144;
pub const SAMPLES: usize = 64;
pub const TEXT: usize = 4096;

const UNKNOWN: u32 = u32::MAX;

fn marked_child(g: &Grammar, p: u32, plan: Option<&Plan>) -> u32 {
    let plan = match plan {
        Some(x) => x,
        None => return NONE,
    };
    if !plan.marks[p as usize] {
        return NONE;
    }
    let mut c = g.parts[p as usize].first;
    while c != NONE {
        if plan.marks[c as usize] {
            return c;
        }
        c = g.parts[c as usize].next;
    }
    NONE
}
