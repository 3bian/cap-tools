// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StepTrap {
    Ecall,
    Ebreak,
    IllegalInstruction,
    Misaligned(u64),
    MemoryFault(u64),
    CapTag,
    CapSeal,
    CapPerm,
    CapBounds,
    TypeError,
    BadArity,
    DepthExceeded,
}

impl StepTrap {
    pub fn message(self) -> &'static [u8] {
        match self {
            StepTrap::Ecall => b"environment call",
            StepTrap::Ebreak => b"breakpoint",
            StepTrap::IllegalInstruction => b"illegal instruction",
            StepTrap::Misaligned(_) => b"misaligned address",
            StepTrap::MemoryFault(_) => b"address outside scratch memory window",
            StepTrap::CapTag => b"capability tag violation",
            StepTrap::CapSeal => b"capability seal violation",
            StepTrap::CapPerm => b"capability permission violation",
            StepTrap::CapBounds => b"capability bounds violation",
            StepTrap::TypeError => b"value type mismatch in semantics expression",
            StepTrap::BadArity => b"wrong argument count in semantics expression",
            StepTrap::DepthExceeded => b"evaluation depth exceeded",
        }
    }
}
