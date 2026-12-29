// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Field {
    pub hi: u8,
    pub lo: u8,
    pub vhi: u8,
    pub vlo: u8,
}
