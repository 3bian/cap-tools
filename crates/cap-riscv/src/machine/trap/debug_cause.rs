// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum DebugCause {
    Ebreak,
    Group,
    HaltRequest,
    Step,
    Trigger,
}

impl DebugCause {
    pub fn code(self) -> u64 {
        match self {
            DebugCause::Ebreak => 1,
            DebugCause::Trigger => 2,
            DebugCause::HaltRequest => 3,
            DebugCause::Step => 4,
            DebugCause::Group => 6,
        }
    }

    pub fn reason(self) -> &'static [u8] {
        match self {
            DebugCause::Ebreak => b"ebreak",
            DebugCause::Group => b"group",
            DebugCause::HaltRequest => b"request",
            DebugCause::Step => b"step",
            DebugCause::Trigger => b"trigger",
        }
    }
}
