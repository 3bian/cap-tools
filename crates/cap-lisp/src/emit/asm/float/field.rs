// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct Field {
    pub offset: u64,
    pub size: u64,
    pub float: bool,
    pub cap: bool,
}
