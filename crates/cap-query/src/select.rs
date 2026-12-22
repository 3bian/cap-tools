// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::aggregate::Aggregate;
use crate::word::Word;
use cap_common::lisp::node::NO_NODE;

pub const OUTPUTS: usize = 16;
pub const JOINS: usize = 8;
pub const GROUPS: usize = 8;

#[derive(Clone, Copy)]
pub struct Output {
    pub name: Word,
    pub aggregate: Option<Aggregate>,
    pub at: u32,
}

#[derive(Clone, Copy)]
pub struct Order {
    pub name: Word,
    pub descending: bool,
    pub at: u32,
}

#[derive(Clone, Copy)]
pub struct Select {
    pub outputs: [Output; OUTPUTS],
    pub output_count: usize,
    pub from: Word,
    pub from_at: u32,
    pub joins: [Word; JOINS],
    pub join_ats: [u32; JOINS],
    pub join_count: usize,
    pub condition: u32,
    pub groups: [Word; GROUPS],
    pub group_ats: [u32; GROUPS],
    pub group_count: usize,
    pub order: Option<Order>,
    pub limit: Option<u64>,
    pub at: u32,
}

impl Select {
    pub fn new(at: u32) -> Select {
        Select {
            outputs: [Output {
                name: Word::empty(),
                aggregate: None,
                at: NO_NODE,
            }; OUTPUTS],
            output_count: 0,
            from: Word::empty(),
            from_at: NO_NODE,
            joins: [Word::empty(); JOINS],
            join_ats: [NO_NODE; JOINS],
            join_count: 0,
            condition: NO_NODE,
            groups: [Word::empty(); GROUPS],
            group_ats: [NO_NODE; GROUPS],
            group_count: 0,
            order: None,
            limit: None,
            at,
        }
    }

    pub fn aggregates(&self) -> bool {
        let mut i = 0;
        while i < self.output_count {
            if self.outputs[i].aggregate.is_some() {
                return true;
            }
            i += 1;
        }
        false
    }
}
