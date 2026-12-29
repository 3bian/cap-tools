// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SummaryNodeKind {
    Local,
    Param,
    Return,
    Global,
    CallbackArg,
}

impl SummaryNodeKind {
    pub fn is_boundary(self) -> bool {
        self != SummaryNodeKind::Local
    }
}
