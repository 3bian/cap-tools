// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::mnemonic::{Role, role};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Write,
    WriteLong,
    Read,
    Branch,
    Jump,
    Unknown,
}

pub fn class(op: &[u8]) -> Class {
    match role(op) {
        Some(Role::Write) => Class::Write,
        Some(Role::WriteLong) => Class::WriteLong,
        Some(Role::Store) => Class::Read,
        Some(Role::Branch) => Class::Branch,
        Some(Role::Jump) => Class::Jump,
        None => Class::Unknown,
    }
}

pub fn dead_at_return(r: u8) -> bool {
    (5..=7).contains(&r) || (12..=17).contains(&r) || (28..=31).contains(&r)
}

pub fn float_dead_at_return(r: u8) -> bool {
    r <= 7 || (12..=17).contains(&r) || (28..=31).contains(&r)
}

pub fn is_callee_saved(r: u8) -> bool {
    r == 8 || r == 9 || (18..=27).contains(&r)
}

pub fn is_float_callee_saved(r: u8) -> bool {
    r == 8 || r == 9 || (18..=27).contains(&r)
}
