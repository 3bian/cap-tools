// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::label::Label;

#[derive(Clone, Copy)]
pub struct LoaderField {
    pub record: Label,
    pub name: Label,
    pub kind: Label,
    pub shift: u32,
    pub round_up: bool,
    pub value: Label,
    pub integer: u64,
    pub compartment: Label,
    pub when_revoker: bool,
    pub library_zero: bool,
}
