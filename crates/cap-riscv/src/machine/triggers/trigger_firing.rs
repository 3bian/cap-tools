// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::machine::trap::DebugCause;
use crate::machine::trap::ExceptionCause;
use crate::machine::trap::Trap;
use crate::machine::trap::TrapCause;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct TriggerFiring {
    pub breakpoint: Option<u64>,
    pub debug: bool,
    pub outputs: u64,
}

impl TriggerFiring {
    pub const BREAKPOINT: u64 = 0;
    pub const DEBUG_MODE: u64 = 1;
    pub const EXTERNAL_FIRST: u64 = 8;
    pub const EXTERNAL_SECOND: u64 = 9;
    pub const NONE: TriggerFiring = TriggerFiring {
        breakpoint: None,
        debug: false,
        outputs: 0,
    };

    pub fn add(&mut self, action: u64, value: u64) {
        match action {
            TriggerFiring::DEBUG_MODE => self.debug = true,
            TriggerFiring::EXTERNAL_FIRST | TriggerFiring::EXTERNAL_SECOND => {
                let output = action - TriggerFiring::EXTERNAL_FIRST;
                self.outputs |= 1u64 << output;
            }
            _ => self.breakpoint = Some(value),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.breakpoint.is_none() && !self.debug && self.outputs == 0
    }

    pub fn trap(&self) -> Option<Trap> {
        if self.debug {
            return Some(Trap {
                cause: TrapCause::Debug(DebugCause::Trigger),
                value: 0,
            });
        }
        match self.breakpoint {
            Some(value) => Some(Trap::exception(ExceptionCause::Breakpoint, value)),
            None => None,
        }
    }
}
