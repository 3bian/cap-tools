// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct SealedSocketCap<'a> {
    pub owner_compartment: &'a [u8],
    pub host: &'a [u8],
    pub port: u16,
    pub is_tcp: bool,
    pub sealed: bool,
}
