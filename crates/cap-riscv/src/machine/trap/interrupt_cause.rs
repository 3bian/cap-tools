// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum InterruptCause {
    MachineExternal,
    MachineSoftware,
    MachineTimer,
    SupervisorExternal,
    SupervisorSoftware,
    SupervisorTimer,
}

impl InterruptCause {
    pub const PRIORITY: [InterruptCause; 6] = [
        InterruptCause::MachineExternal,
        InterruptCause::MachineSoftware,
        InterruptCause::MachineTimer,
        InterruptCause::SupervisorExternal,
        InterruptCause::SupervisorSoftware,
        InterruptCause::SupervisorTimer,
    ];

    pub fn bit(&self) -> u64 {
        1 << self.code()
    }

    pub fn code(&self) -> u64 {
        match self {
            InterruptCause::MachineExternal => 11,
            InterruptCause::MachineSoftware => 3,
            InterruptCause::MachineTimer => 7,
            InterruptCause::SupervisorExternal => 9,
            InterruptCause::SupervisorSoftware => 1,
            InterruptCause::SupervisorTimer => 5,
        }
    }

    pub fn name(&self) -> &'static [u8] {
        match self {
            InterruptCause::MachineExternal => b"machine-external",
            InterruptCause::MachineSoftware => b"machine-software",
            InterruptCause::MachineTimer => b"machine-timer",
            InterruptCause::SupervisorExternal => b"supervisor-external",
            InterruptCause::SupervisorSoftware => b"supervisor-software",
            InterruptCause::SupervisorTimer => b"supervisor-timer",
        }
    }
}
