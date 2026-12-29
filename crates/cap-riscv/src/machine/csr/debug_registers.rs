// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::isa::Privilege;
use crate::machine::addresses as address;

use super::CAUSE_SHIFT;
use super::EBREAK_MACHINE;
use super::EBREAK_SUPERVISOR;
use super::EBREAK_USER;
use super::PRIVILEGE;
use super::STEP;
use super::STEP_INTERRUPTS;
use super::STOP_COUNT;
use super::STOP_TIME;
use super::VERSION;
use super::VERSION_SHIFT;
use super::flag_bit;

#[derive(Clone, Eq, PartialEq)]
pub struct DebugRegisters {
    pub cause: u64,
    pub ebreak_machine: bool,
    pub ebreak_supervisor: bool,
    pub ebreak_user: bool,
    pub pc: u64,
    pub privilege: Privilege,
    pub scratch: [u64; 2],
    pub step: bool,
    pub step_interrupts: bool,
    pub(super) supervisor: bool,
    pub(super) user: bool,
}

impl DebugRegisters {
    pub fn breaks_into_debug(&self, privilege: Privilege) -> bool {
        match privilege {
            Privilege::Machine => self.ebreak_machine,
            Privilege::Supervisor => self.ebreak_supervisor,
            Privilege::User => self.ebreak_user,
        }
    }

    pub fn new(supervisor: bool, user: bool) -> DebugRegisters {
        DebugRegisters {
            cause: 0,
            ebreak_machine: false,
            ebreak_supervisor: false,
            ebreak_user: false,
            pc: 0,
            privilege: Privilege::Machine,
            scratch: [0; 2],
            step: false,
            step_interrupts: false,
            supervisor,
            user,
        }
    }

    pub fn read(&self, csr: u16) -> Option<u64> {
        let value = match csr {
            address::DCSR => {
                (VERSION << VERSION_SHIFT)
                    | flag_bit(self.ebreak_machine, EBREAK_MACHINE)
                    | flag_bit(self.ebreak_supervisor, EBREAK_SUPERVISOR)
                    | flag_bit(self.ebreak_user, EBREAK_USER)
                    | flag_bit(self.step_interrupts, STEP_INTERRUPTS)
                    | STOP_COUNT
                    | STOP_TIME
                    | (self.cause << CAUSE_SHIFT)
                    | flag_bit(self.step, STEP)
                    | self.privilege.bits()
            }
            address::DPC => self.pc,
            address::DSCRATCH0 => self.scratch[0],
            address::DSCRATCH1 => self.scratch[1],
            _ => return None,
        };
        Some(value)
    }

    pub fn write(&mut self, csr: u16, value: u64, compressed: bool) -> bool {
        match csr {
            address::DCSR => {
                self.ebreak_machine = value & EBREAK_MACHINE != 0;
                self.ebreak_supervisor = self.supervisor && value & EBREAK_SUPERVISOR != 0;
                self.ebreak_user = self.user && value & EBREAK_USER != 0;
                self.step_interrupts = value & STEP_INTERRUPTS != 0;
                self.step = value & STEP != 0;
                match Privilege::from_bits(value & PRIVILEGE) {
                    Some(Privilege::Supervisor) if !self.supervisor => {}
                    Some(Privilege::User) if !self.user => {}
                    Some(privilege) => self.privilege = privilege,
                    None => {}
                }
            }
            address::DPC => self.pc = value & if compressed { !1 } else { !3 },
            address::DSCRATCH0 => self.scratch[0] = value,
            address::DSCRATCH1 => self.scratch[1] = value,
            _ => return false,
        }
        true
    }
}
