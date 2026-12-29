// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Value {
    pub ty: u32,
    pub params: u32,
    pub first: u64,
    pub function: bool,
    pub variadic: bool,
    pub external: bool,
}
