// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum ExitStatus {
    TrapLoop,
    Firmware(u8),
    InputOutputFailed,
    Limit,
    InternalError,
    Refused,
    Success,
}

impl ExitStatus {
    pub fn code(&self) -> u8 {
        match self {
            ExitStatus::TrapLoop => 122,
            ExitStatus::Firmware(code) => {
                if *code > 120 {
                    120
                } else {
                    *code
                }
            }
            ExitStatus::InputOutputFailed => 123,
            ExitStatus::Limit => 121,
            ExitStatus::InternalError => 125,
            ExitStatus::Refused => 2,
            ExitStatus::Success => 0,
        }
    }
}
