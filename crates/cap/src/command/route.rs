// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Route {
    BuiltIn,
    Inspect(&'static [u8]),
    MakeDriver(&'static [u8]),
    Tool(&'static [u8]),
}
