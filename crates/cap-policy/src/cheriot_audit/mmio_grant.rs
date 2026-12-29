// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct MmioGrant<'a> {
    pub compartment: &'a [u8],
    pub device: &'a [u8],
    pub base: u64,
    pub size: u64,
}
