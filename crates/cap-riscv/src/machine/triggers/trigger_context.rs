// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::isa::Privilege;
use crate::machine::status;
use crate::machine::trap::ExceptionCause;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct TriggerContext {
    pub asid: u64,
    pub machine_trigger_enable: bool,
    pub medeleg: u64,
    pub mstatus: u64,
    pub uses_tcontrol: bool,
}

impl TriggerContext {
    pub fn is_prevented(&self, privilege: Privilege) -> bool {
        if self.uses_tcontrol {
            return privilege == Privilege::Machine && !self.machine_trigger_enable;
        }
        match privilege {
            Privilege::Machine => self.mstatus & status::MIE == 0,
            Privilege::Supervisor => {
                self.medeleg & (1 << ExceptionCause::Breakpoint.code()) != 0
                    && self.mstatus & status::SIE == 0
            }
            Privilege::User => false,
        }
    }
}
