// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct CheriotLibcallAudit<'a> {
    pub name: &'a [u8],
    pub mutable_globals_bytes: u64,
    pub bypasses_switcher: bool,
}
