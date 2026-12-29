// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    Reported,
    Full,
    Unwritten,
    Unread,
    Beyond,
    Evicted,
    Pages,
}
