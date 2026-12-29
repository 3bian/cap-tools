// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::lex::token::Token;

use super::state::{MANGLED, NAME, NO_PARAM, NONE, PARAMS, Reach, Role};

#[derive(Clone, Copy)]
pub struct Member {
    pub class: usize,
    pub name: [u8; NAME],
    pub length: usize,
    pub(crate) role: Role,
    pub virtual_: bool,
    pub pure: bool,
    pub final_: bool,
    pub slot: u32,
    pub constant: bool,
    pub volatile_: bool,
    pub field_class: usize,
    pub(crate) field_reach: Reach,
    pub mangled: [u8; MANGLED],
    pub mangled_length: usize,
    pub signature: (u64, u64),
    pub body: (u64, u64),
    pub references: u32,
    pub reads: u32,
    pub classes: [u32; PARAMS],
    pub token: Token,
    pub deferred: bool,
    pub used: bool,
    pub written: bool,
    pub static_: bool,
    pub template: usize,
    pub instance: usize,
    pub capture: u8,
    pub mutable_: bool,
    pub no_unique_address: bool,
    pub explicit_this: bool,
    pub noexcept_: bool,
    pub override_: bool,
    pub explicit_: bool,
    pub ref_qual: u8,
    pub defaulted: bool,
    pub deleted: bool,
    pub constexpr_: bool,
    pub always_inline: bool,
    pub inherited: usize,
}

impl Member {
    pub fn mangled(&self) -> &[u8] {
        &self.mangled[..self.mangled_length]
    }

    pub fn name(&self) -> &[u8] {
        &self.name[..self.length]
    }

    pub(crate) fn new() -> Member {
        Member {
            class: NONE,
            name: [0; NAME],
            length: 0,
            role: Role::Field,
            virtual_: false,
            pure: false,
            final_: false,
            slot: 0,
            constant: false,
            volatile_: false,
            field_class: NONE,
            field_reach: Reach::Plain,
            mangled: [0; MANGLED],
            mangled_length: 0,
            signature: (0, 0),
            body: (0, 0),
            references: 0,
            reads: 0,
            classes: [NO_PARAM; PARAMS],
            token: Token::new(crate::lex::kind::Kind::End),
            deferred: false,
            used: false,
            written: false,
            static_: false,
            template: NONE,
            instance: NONE,
            capture: 0,
            mutable_: false,
            no_unique_address: false,
            explicit_this: false,
            noexcept_: false,
            override_: false,
            explicit_: false,
            ref_qual: 0,
            defaulted: false,
            deleted: false,
            constexpr_: false,
            always_inline: false,
            inherited: NONE,
        }
    }
}
