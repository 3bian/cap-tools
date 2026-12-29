// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct CheriotCompartmentBudget<'a> {
    pub name: &'a [u8],
    pub mutable_globals_bytes: u64,
    pub cgp_waived: bool,
    pub max_export_displacement: u64,
}
