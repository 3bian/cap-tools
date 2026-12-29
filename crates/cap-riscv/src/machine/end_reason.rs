// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::ExitStatus;


#[derive(Clone, Copy, Eq, PartialEq)]
pub enum EndReason {
    TrapLoop,
    Firmware(u64),
    Limit,
    Stopped,
}

impl EndReason {
    pub fn code(&self) -> u64 {
        match self {
            EndReason::Firmware(code) => *code,
            _ => self.status().code() as u64,
        }
    }

    pub fn name(&self) -> &'static [u8] {
        match self {
            EndReason::TrapLoop => b"trap-loop",
            EndReason::Firmware(_) => b"firmware",
            EndReason::Limit => b"limit",
            EndReason::Stopped => b"stopped",
        }
    }

    pub fn status(&self) -> ExitStatus {
        match self {
            EndReason::TrapLoop => ExitStatus::TrapLoop,
            EndReason::Firmware(0) | EndReason::Stopped => ExitStatus::Success,
            EndReason::Firmware(code) => {
                ExitStatus::Firmware(if *code > 120 { 120 } else { *code as u8 })
            }
            EndReason::Limit => ExitStatus::Limit,
        }
    }
}
