// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConcurrencyIssueKind {
    DataRace,
    LockOrderDeadlock,
    IsrRace,
    UnwindBypass,
}

impl ConcurrencyIssueKind {
    pub fn name(self) -> &'static [u8] {
        match self {
            ConcurrencyIssueKind::DataRace => b"data-race",
            ConcurrencyIssueKind::LockOrderDeadlock => b"lock-order-deadlock",
            ConcurrencyIssueKind::IsrRace => b"isr-race",
            ConcurrencyIssueKind::UnwindBypass => b"unwind-bypass",
        }
    }
}
