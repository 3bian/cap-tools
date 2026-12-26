// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::isa::Extension;
use crate::isa::Isa;
use crate::isa::Privilege;
use crate::isa::Xlen;
use crate::machine::csr::CapabilityRegisters;
use crate::machine::csr::Csrs;
use crate::machine::csr::YRegisters;
use crate::machine::csr::{ENVIRONMENT_CAPABILITIES, ENVIRONMENT_CAPABILITIES_ZCHERI};
use crate::machine::float::FloatFormat;
use crate::machine::status;
use crate::machine::trap::InterruptCause;
use crate::machine::trap::Trap;
use crate::machine::trap::TrapCause;
use crate::machine::vector::DEFAULT_VLEN;
use crate::machine::vector::VectorState;
use cap_common_riscv::capability::y::Capability as Y128;
use cap_common_riscv::capability::y::PointerMode;

#[derive(Clone, Eq, PartialEq)]
pub struct Hart {
    pub capabilities: bool,
    pub capability_registers: CapabilityRegisters,
    pub csrs: Csrs,
    pub embedded: bool,
    pub float_format: Option<FloatFormat>,
    pub float_registers: [u64; 32],
    pub identifier: u64,
    pub integer_floats: bool,
    pub metadata: [u64; 32],
    pub pc: u64,
    pub privilege: Privilege,
    pub registers: [u64; 32],
    pub reservation: Option<u64>,
    pub stall: u64,
    pub stopped: bool,
    pub tags: u32,
    pub trigger_outputs: u64,
    pub vector: bool,
    pub vector_state: VectorState,
    pub waiting_until: Option<u64>,
    pub xlen: Xlen,
    pub y: bool,
    pub y_registers: YRegisters,
    pub zyhybrid: bool,
}

impl Hart {
    pub const BLANK: Hart = Hart {
        capabilities: false,
        capability_registers: CapabilityRegisters::BLANK,
        csrs: Csrs::BLANK,
        embedded: false,
        float_format: None,
        float_registers: [0; 32],
        identifier: 0,
        integer_floats: false,
        metadata: [0; 32],
        pc: 0,
        privilege: Privilege::Machine,
        registers: [0; 32],
        reservation: None,
        stall: 0,
        stopped: false,
        tags: 0,
        trigger_outputs: 0,
        vector: false,
        vector_state: VectorState::BLANK,
        waiting_until: None,
        xlen: Xlen::Rv32,
        y: false,
        y_registers: YRegisters::BLANK,
        zyhybrid: false,
    };

    pub fn new(identifier: u64, isa: &Isa, entry: u64) -> Hart {
        Hart {
            capabilities: isa.has(Extension::Xcheriot),
            capability_registers: CapabilityRegisters::new(),
            csrs: Csrs::new(isa, identifier),
            embedded: isa.has(Extension::E),
            float_format: if isa.has(Extension::D) {
                Some(FloatFormat::Double)
            } else if isa.has(Extension::F) {
                Some(FloatFormat::Single)
            } else {
                None
            },
            float_registers: [0; 32],
            identifier,
            integer_floats: isa.has(Extension::Zfinx),
            metadata: [0; 32],
            pc: entry,
            privilege: Privilege::Machine,
            registers: [0; 32],
            reservation: None,
            tags: 0,
            stall: 0,
            stopped: false,
            trigger_outputs: 0,
            vector: isa.has(Extension::V),
            vector_state: VectorState::new(DEFAULT_VLEN),
            waiting_until: None,
            xlen: isa.xlen,
            y: isa.has(Extension::Y),
            y_registers: YRegisters::new(entry, isa.has(Extension::Zyhybrid)),
            zyhybrid: isa.has(Extension::Zyhybrid),
        }
    }

    pub fn set_vlen(&mut self, vlen: u32) {
        self.vector_state = VectorState::new(vlen);
        self.csrs.set_vlen(self.vector_state.vlen);
    }

    pub fn pending_interrupt(&self) -> Option<InterruptCause> {
        let pending = self.csrs.pending_interrupts() & self.csrs.mie;
        if pending == 0 {
            return None;
        }
        let machine_enabled = self.privilege.bits() < Privilege::Machine.bits()
            || self.csrs.mstatus & status::MIE != 0;
        let supervisor_enabled = self.privilege.bits() < Privilege::Supervisor.bits()
            || (self.privilege == Privilege::Supervisor && self.csrs.mstatus & status::SIE != 0);
        let mut index = 0;
        while index < InterruptCause::PRIORITY.len() {
            let cause = InterruptCause::PRIORITY[index];
            index += 1;
            let bit = cause.bit();
            if pending & bit == 0 {
                continue;
            }
            let delegated = self.csrs.mideleg & bit != 0;
            if !delegated && machine_enabled {
                return Some(cause);
            }
            if delegated
                && supervisor_enabled
                && self.privilege.bits() <= Privilege::Supervisor.bits()
            {
                return Some(cause);
            }
        }
        None
    }

    pub fn take_trap(&mut self, trap: Trap) {
        let from = self.privilege;
        let context = self.csrs.trigger_context();
        if let Some(triggers) = self.csrs.triggers.as_mut() {
            triggers.match_instructions(from, context.is_prevented(from), context);
        }
        let interrupt = trap.cause.is_interrupt();
        let code = trap.cause.code();
        let delegation = if interrupt {
            self.csrs.mideleg
        } else {
            self.csrs.medeleg
        };
        let to_supervisor = self.csrs.supervisor
            && self.privilege.bits() <= Privilege::Supervisor.bits()
            && delegation & (1 << code) != 0;
        let cause = if interrupt {
            (1u64 << (self.xlen.bits() - 1)) | code
        } else {
            code
        };
        let cause = self.xlen.unsigned(cause);
        let value = self.xlen.unsigned(trap.value);
        let pc = self.xlen.unsigned(self.pc);
        let mut mstatus = self.csrs.mstatus;
        let vector = if to_supervisor {
            self.csrs.sepc = pc;
            self.csrs.scause = cause;
            self.csrs.stval = value;
            let enabled = mstatus & status::SIE != 0;
            mstatus = (mstatus & !(status::SPIE | status::SPP | status::SIE))
                | if enabled { status::SPIE } else { 0 };
            if self.privilege == Privilege::Supervisor {
                mstatus |= status::SPP;
            }
            self.privilege = Privilege::Supervisor;
            if self.y {
                self.y_registers.sepc = self.trap_return_capability(pc);
                self.csrs.sepc = self.y_registers.sepc.address;
            }
            self.csrs.stvec
        } else {
            self.csrs.mepc = pc;
            self.csrs.mcause = cause;
            self.csrs.mtval = value;
            let enabled = mstatus & status::MIE != 0;
            mstatus = (mstatus & !(status::MPIE | status::MPP | status::MIE))
                | if enabled { status::MPIE } else { 0 };
            mstatus |= self.privilege.bits() << status::MPP_SHIFT;
            self.privilege = Privilege::Machine;
            if let Some(triggers) = self.csrs.triggers.as_mut() {
                triggers.trap_into_machine();
            }
            if self.capabilities {
                let registers = &mut self.capability_registers;
                registers.mepcc = registers.pcc.set_address(pc as u32).capability;
                registers.pcc = registers.mtcc;
                registers.mtcc.address as u64
            } else {
                if self.y {
                    self.y_registers.mepc = self.trap_return_capability(pc);
                    self.csrs.mepc = self.y_registers.mepc.address;
                }
                self.csrs.mtvec
            }
        };
        self.csrs.mstatus = mstatus;
        let base = vector & !3;
        self.pc = match (vector & 3, trap.cause) {
            (1, TrapCause::Interrupt(_)) => base.wrapping_add(4 * code),
            _ => base,
        };
        self.pc = self.xlen.unsigned(self.pc);
        if self.y {
            let vector = if to_supervisor {
                self.y_registers.stvec
            } else {
                self.y_registers.mtvec
            };
            let mut pcc = vector;
            pcc.address = self.pc;
            self.y_registers.pcc = pcc;
        }
        self.reservation = None;
        self.waiting_until = None;
        let to = self.privilege;
        let context = self.csrs.trigger_context();
        if let Some(triggers) = self.csrs.triggers.as_mut() {
            if interrupt {
                triggers.match_interrupt(code, from, to, context);
            } else {
                triggers.match_exception(code, from, to, context);
            }
        }
    }

    pub fn capability_mode(&self) -> bool {
        self.y
            && self.capability_registers_enabled()
            && self.y_registers.pcc.mode() == PointerMode::Capability
    }

    pub fn capability_registers_enabled(&self) -> bool {
        let cre = ENVIRONMENT_CAPABILITIES | ENVIRONMENT_CAPABILITIES_ZCHERI;
        let machine = self.csrs.menvcfg & cre != 0;
        let supervisor = self.csrs.senvcfg & cre != 0;
        match self.privilege {
            Privilege::Machine => true,
            Privilege::Supervisor => machine,
            Privilege::User => machine && (!self.csrs.supervisor || supervisor),
        }
    }

    pub fn trap_target(&self, trap: &Trap) -> u64 {
        let interrupt = trap.cause.is_interrupt();
        let delegation = if interrupt {
            self.csrs.mideleg
        } else {
            self.csrs.medeleg
        };
        let to_supervisor = self.csrs.supervisor
            && self.privilege.bits() <= Privilege::Supervisor.bits()
            && delegation & (1 << trap.cause.code()) != 0;
        let vector = if to_supervisor {
            self.csrs.stvec
        } else if self.capabilities {
            self.capability_registers.mtcc.address as u64
        } else {
            self.csrs.mtvec
        };
        vector & !3
    }

    fn trap_return_capability(&self, pc: u64) -> Y128 {
        let result = self.y_registers.pcc.set_address(pc);
        let moved = result.capability;
        let aligned = if self.csrs.compressed {
            pc & !1
        } else {
            pc & !3
        };
        moved.set_address_checked(aligned, true)
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct CsrWrites {
    count: usize,
    entries: [(u16, u64); 6],
}

impl CsrWrites {
    pub const EMPTY: CsrWrites = CsrWrites {
        count: 0,
        entries: [(0, 0); 6],
    };

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn entry(&self, index: usize) -> (u16, u64) {
        self.entries[index]
    }

    pub fn clear(&mut self) {
        self.count = 0;
    }

    pub fn push(&mut self, write: (u16, u64)) {
        if self.count < 6 {
            self.entries[self.count] = write;
            self.count += 1;
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct RetireRecord {
    pub csr_writes: CsrWrites,
    pub float_register_write: Option<(u32, u64)>,
    pub register_capability: Option<(u64, bool)>,
    pub register_write: Option<(u32, u64)>,
}

impl RetireRecord {
    pub const BLANK: RetireRecord = RetireRecord {
        csr_writes: CsrWrites::EMPTY,
        float_register_write: None,
        register_capability: None,
        register_write: None,
    };

    pub fn reset(&mut self) {
        self.csr_writes.clear();
        self.float_register_write = None;
        self.register_capability = None;
        self.register_write = None;
    }
}
