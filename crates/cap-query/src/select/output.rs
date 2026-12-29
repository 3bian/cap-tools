// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::aggregate::Aggregate;
use crate::word::Word;

#[derive(Clone, Copy)]
pub struct Output {
    pub name: Word,
    pub aggregate: Option<Aggregate>,
    pub at: u32,
}
