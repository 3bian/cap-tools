// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::label::Label;

#[derive(Clone, Copy)]
pub struct Device {
    pub name: Label,
    pub address: u64,
    pub size: u64,
}
