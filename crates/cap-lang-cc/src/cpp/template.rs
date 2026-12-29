// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::lex::token::Token;

use super::range::Range;
use super::state::{NAME, NONE, PARAMETERS, TYPE};

#[derive(Clone, Copy)]
pub struct Template {
    pub name: [u8; NAME],
    pub length: usize,
    pub refused: bool,
    pub parameters: [u32; PARAMETERS],
    pub count: usize,
    pub tokens: Range,
    pub namespace: usize,
    pub signature: (u64, u64),
    pub references: u32,
    pub reads: u32,
    pub token: Token,
    pub end: u64,
    pub class: bool,
    pub defined: bool,
    pub defaults: [Range; PARAMETERS],
    pub primary: usize,
    pub pattern: [u8; TYPE],
    pub pattern_length: usize,
    pub pattern_tokens: Range,
    pub member_of: usize,
    pub overload: usize,
    pub owner: usize,
    pub member: usize,
    pub specialises: usize,
    pub pack: usize,
    pub expanded_from: usize,
    pub arity: usize,
    pub mangle_with: usize,
    pub values: u32,
    pub value_types: [(u64, u64); PARAMETERS],
    pub value_of: [usize; PARAMETERS],
    pub concept: bool,
    pub variable: bool,
    pub alias: bool,
    pub requires: Range,
    pub trailing: Range,
    pub constraints: [usize; PARAMETERS],
    pub constraint_args: [Range; PARAMETERS],
    pub template_params: u32,
    pub pack_after: bool,
    pub always_inline: bool,
    pub pack_mask: u32,
    pub nested_owner: usize,
}

impl Template {
    pub fn name(&self) -> &[u8] {
        &self.name[..self.length]
    }

    pub fn new(token: Token, namespace: usize) -> Template {
        Template {
            name: [0; NAME],
            length: 0,
            refused: false,
            parameters: [0; PARAMETERS],
            count: 0,
            tokens: Range::new(),
            namespace,
            signature: (0, 0),
            references: 0,
            reads: 0,
            token,
            end: 0,
            class: false,
            defined: false,
            defaults: [Range::new(); PARAMETERS],
            primary: NONE,
            pattern: [0; TYPE],
            pattern_length: 0,
            pattern_tokens: Range::new(),
            member_of: NONE,
            overload: 0,
            owner: NONE,
            member: NONE,
            specialises: NONE,
            pack: NONE,
            expanded_from: NONE,
            arity: 0,
            mangle_with: NONE,
            values: 0,
            value_types: [(0, 0); PARAMETERS],
            value_of: [NONE; PARAMETERS],
            concept: false,
            variable: false,
            alias: false,
            requires: Range::new(),
            trailing: Range::new(),
            constraints: [NONE; PARAMETERS],
            constraint_args: [Range::new(); PARAMETERS],
            template_params: 0,
            pack_after: false,
            always_inline: false,
            pack_mask: 0,
            nested_owner: NONE,
        }
    }

    pub fn pattern(&self) -> &[u8] {
        &self.pattern[..self.pattern_length]
    }
}
