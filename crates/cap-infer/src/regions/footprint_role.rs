// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// Native CAP LISP bi-abductive footprint role (`RETRO-020`, `INF-011`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FootprintRole {
    Unused,
    Consumer,
    BorrowerRead,
    BorrowerWrite,
    Retainer,
    Unknown,
}
