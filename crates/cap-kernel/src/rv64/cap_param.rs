// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT


#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CapParam {
    pub reg: u8,
    pub base: u16,
    pub top: u16,
    pub addr: u16,
    pub perms: u16,
}
