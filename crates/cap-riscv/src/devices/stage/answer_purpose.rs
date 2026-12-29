// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum AnswerPurpose {
    AllRegisters,
    Capabilities,
    CapabilityFor(u64, u32),
    CapabilityOne(u32),
    Ignore,
    Memory,
    MemoryFor(u64),
    Okay,
    OneRegister(u64),
    StackFor(u64),
    Stepping,
    Value,
    VariablesFor(u64),
}
