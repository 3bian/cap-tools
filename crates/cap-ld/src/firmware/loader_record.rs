// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::label::Label;

#[derive(Clone, Copy)]
pub struct LoaderRecord {
    pub name: Label,
    pub size: u64,
}
