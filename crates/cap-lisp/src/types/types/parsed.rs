// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::macroexpand::macroexpand::Fault;

use super::super::info::Ty;

pub enum Parsed {
    Type(Ty),
    Bad(Fault),
}
