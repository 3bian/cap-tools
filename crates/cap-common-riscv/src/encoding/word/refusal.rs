// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Register(usize),
    Range(usize),
    Same(u16, u16),
}
