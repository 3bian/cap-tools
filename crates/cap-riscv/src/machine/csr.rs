// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::isa::Extension;
use crate::isa::Isa;
use crate::isa::Privilege;
use crate::isa::Xlen;
use crate::machine::addresses as address;
use crate::machine::protection::PhysicalMemoryProtection;
use crate::machine::status;
use crate::machine::trap::ExceptionCause;
use crate::machine::trap::InterruptCause;
use crate::machine::triggers::TriggerContext;
use crate::machine::triggers::Triggers;
use cap_common_riscv::capability::cheriot::Capability;
use cap_common_riscv::capability::y::Capability as Y128;
use cap_common_riscv::capability::y::PointerMode;

pub const ENVIRONMENT_ADUE: u64 = 1 << 61;
pub const ENVIRONMENT_CAPABILITIES: u64 = 1 << 9;
pub const ENVIRONMENT_CAPABILITIES_ZCHERI: u64 = 1 << 28;
pub const ENVIRONMENT_PBMTE: u64 = 1 << 62;
pub const ENVIRONMENT_STCE: u64 = 1 << 63;

#[derive(Clone, Eq, PartialEq)]
pub struct Csrs {
    pub compressed: bool,
    pub cycle: u64,
    pub cycles_per_tick: u64,
    pub debug: Option<DebugRegisters>,
    pub debug_mode: bool,
    pub environment_fixed: u64,
    pub environment_mask: u64,
    pub fcsr: u64,
    pub float: bool,
    pub float_in_integers: bool,
    pub hardware_interrupts: u64,
    pub hart_identifier: u64,
    pub hpm_counters: [u64; 29],
    pub hpm_events: [u64; 29],
    pub mcause: u64,
    pub mcounteren: u64,
    pub mcountinhibit: u64,
    pub mcycle: u64,
    pub medeleg: u64,
    pub menvcfg: u64,
    pub mepc: u64,
    pub mideleg: u64,
    pub mie: u64,
    pub minstret: u64,
    pub mip: u64,
    pub misa: u64,
    pub mscratch: u64,
    pub mstatus: u64,
    pub mtval: u64,
    pub mtvec: u64,
    pub physical_memory_protection: PhysicalMemoryProtection,
    pub satp: u64,
    pub scause: u64,
    pub scounteren: u64,
    pub senvcfg: u64,
    pub sepc: u64,
    pub sscratch: u64,
    pub stimecmp: u64,
    pub stval: u64,
    pub stvec: u64,
    pub supervisor: bool,
    pub time_offset: u64,
    pub triggers: Option<Triggers>,
    pub user: bool,
    pub vector: bool,
    pub vl: u64,
    pub vlenb: u64,
    pub vstart: u64,
    pub vtype: u64,
    pub vxrm: u64,
    pub vxsat: u64,
    pub xlen: Xlen,
    pub y: bool,
}

impl Csrs {
    pub const BLANK: Csrs = Csrs {
        compressed: false,
        cycle: 0,
        cycles_per_tick: 1,
        debug: None,
        debug_mode: false,
        environment_fixed: 0,
        environment_mask: 0,
        fcsr: 0,
        float: false,
        float_in_integers: false,
        hardware_interrupts: 0,
        hart_identifier: 0,
        hpm_counters: [0; 29],
        hpm_events: [0; 29],
        mcause: 0,
        mcounteren: 0,
        mcountinhibit: 0,
        mcycle: 0,
        medeleg: 0,
        menvcfg: 0,
        mepc: 0,
        mideleg: 0,
        mie: 0,
        minstret: 0,
        mip: 0,
        misa: 0,
        mscratch: 0,
        mstatus: 0,
        mtval: 0,
        mtvec: 0,
        physical_memory_protection: PhysicalMemoryProtection::BLANK,
        satp: 0,
        scause: 0,
        scounteren: 0,
        senvcfg: 0,
        sepc: 0,
        sscratch: 0,
        stimecmp: u64::MAX,
        stval: 0,
        stvec: 0,
        supervisor: false,
        time_offset: 0,
        triggers: None,
        user: false,
        vector: false,
        vl: 0,
        vlenb: 16,
        vstart: 0,
        vtype: 0,
        vxrm: 0,
        vxsat: 0,
        xlen: Xlen::Rv32,
        y: false,
    };

    pub fn accrue_float_flags(&mut self, flags: u64) {
        if self.fcsr | flags != self.fcsr {
            self.write_float_control(self.fcsr | flags);
        }
    }

    pub fn interrupt_enable_mask(&self) -> u64 {
        if self.supervisor { 0xaaa } else { 0x888 }
    }

    pub fn new(isa: &Isa, hart_identifier: u64) -> Csrs {
        let xlen = isa.xlen;
        let supervisor = isa.has(Extension::S);
        let user = isa.has(Extension::U);
        let mut mstatus = 0;
        if xlen == Xlen::Rv64 {
            if supervisor {
                mstatus |= xlen.machine_xlen_field() << status::SXL_SHIFT;
            }
            if user {
                mstatus |= xlen.machine_xlen_field() << status::UXL_SHIFT;
            }
        }
        if !user {
            mstatus |= Privilege::Machine.bits() << status::MPP_SHIFT;
        }
        let vector = isa.has(Extension::V);
        if vector {
            mstatus |= status::VS_INITIAL;
        }
        let vill = 1u64 << (xlen.bits() - 1);
        let purecap = if isa.has(Extension::Y) && !isa.has(Extension::Zyhybrid) {
            ENVIRONMENT_CAPABILITIES
        } else {
            0
        };
        Csrs {
            compressed: isa.has(Extension::C),
            cycle: 0,
            cycles_per_tick: 1,
            debug: if isa.has(Extension::Sdext) {
                Some(DebugRegisters::new(supervisor, user))
            } else {
                None
            },
            debug_mode: false,
            environment_fixed: purecap,
            environment_mask: if isa.has(Extension::Zyhybrid) {
                ENVIRONMENT_CAPABILITIES | ENVIRONMENT_CAPABILITIES_ZCHERI | 1
            } else {
                1
            },
            fcsr: 0,
            float: isa.has(Extension::F),
            float_in_integers: isa.has(Extension::Zfinx),
            hardware_interrupts: 0,
            hart_identifier,
            hpm_counters: [0; 29],
            hpm_events: [0; 29],
            mcause: 0,
            mcounteren: 0,
            mcountinhibit: 0,
            mcycle: 0,
            medeleg: 0,
            menvcfg: purecap,
            mepc: 0,
            mideleg: 0,
            mie: 0,
            minstret: 0,
            mip: 0,
            misa: isa.misa(),
            mscratch: 0,
            mstatus,
            mtval: 0,
            mtvec: 0,
            physical_memory_protection: PhysicalMemoryProtection::new(xlen),
            satp: 0,
            scause: 0,
            scounteren: 0,
            senvcfg: purecap,
            sepc: 0,
            sscratch: 0,
            stimecmp: u64::MAX,
            stval: 0,
            stvec: 0,
            supervisor,
            time_offset: 0,
            triggers: if isa.has(Extension::Sdtrig) {
                Some(Triggers::new(
                    xlen,
                    supervisor,
                    user,
                    isa.has(Extension::Sdext),
                ))
            } else {
                None
            },
            user,
            vector,
            vl: 0,
            vlenb: 16,
            vstart: 0,
            vtype: if vector { vill } else { 0 },
            vxrm: 0,
            vxsat: 0,
            xlen,
            y: isa.has(Extension::Y),
        }
    }

    pub fn set_vlen(&mut self, vlen: u32) {
        self.vlenb = u64::from(vlen / 8);
    }

    pub fn pending_interrupts(&self) -> u64 {
        let mut pending = self.mip | self.hardware_interrupts;
        if self.supervisor && self.menvcfg & ENVIRONMENT_STCE != 0 {
            let stip = InterruptCause::SupervisorTimer.bit();
            if self.time() >= self.stimecmp {
                pending |= stip;
            } else {
                pending &= !stip;
            }
        }
        pending
    }

    fn check_stimecmp_access(&self, privilege: Privilege) -> bool {
        if !self.supervisor {
            return false;
        }
        if privilege == Privilege::Machine {
            return true;
        }
        self.menvcfg & ENVIRONMENT_STCE != 0 && self.mcounteren & (1 << 1) != 0
    }

    fn machine_environment_mask(&self) -> u64 {
        let mut mask = self.environment_mask;
        if self.supervisor {
            mask |= ENVIRONMENT_ADUE | ENVIRONMENT_PBMTE | ENVIRONMENT_STCE;
        }
        mask
    }

    fn high(&self, value: u64) -> Option<u64> {
        if self.xlen == Xlen::Rv32 {
            Some(value >> 32)
        } else {
            None
        }
    }

    pub fn read(&self, csr: u16, privilege: Privilege) -> Option<u64> {
        if Csrs::minimum_privilege(csr).bits() > privilege.bits() {
            return None;
        }
        let value = match csr {
            address::CYCLE | address::INSTRET | address::TIME => {
                self.check_counter_enable(csr - address::CYCLE, privilege)?;
                match csr {
                    address::CYCLE => self.mcycle,
                    address::INSTRET => self.minstret,
                    _ => self.time(),
                }
            }
            address::CYCLEH | address::INSTRETH | address::TIMEH => {
                self.check_counter_enable(csr - address::CYCLEH, privilege)?;
                match csr {
                    address::CYCLEH => self.high(self.mcycle)?,
                    address::INSTRETH => self.high(self.minstret)?,
                    _ => self.high(self.time())?,
                }
            }
            address::FCSR if self.is_float_enabled() => self.fcsr,
            address::FFLAGS if self.is_float_enabled() => self.fcsr & 0x1f,
            address::FRM if self.is_float_enabled() => self.rounding_mode(),
            c if c >= address::HPMCOUNTER3 && c <= address::HPMCOUNTER31 => {
                self.check_counter_enable(csr - address::CYCLE, privilege)?;
                self.hpm_counters[usize::from(csr - address::HPMCOUNTER3)]
            }
            c if c >= address::HPMCOUNTER3H && c <= address::HPMCOUNTER31H => {
                self.check_counter_enable(csr - address::CYCLEH, privilege)?;
                self.high(self.hpm_counters[usize::from(csr - address::HPMCOUNTER3H)])?
            }
            address::MARCHID | address::MCONFIGPTR | address::MIMPID | address::MVENDORID => 0,
            address::MCAUSE => self.mcause,
            address::MCOUNTEREN if self.user => self.mcounteren,
            address::MCOUNTINHIBIT => self.mcountinhibit,
            address::MCYCLE => self.mcycle,
            address::MCYCLEH => self.high(self.mcycle)?,
            address::MEDELEG if self.supervisor => self.medeleg,
            address::MEDELEGH if self.supervisor => self.high(self.medeleg)?,
            address::MENVCFG if self.user => self.menvcfg,
            address::MENVCFGH if self.user => self.high(self.menvcfg)?,
            address::MEPC => self.read_exception_program_counter(self.mepc),
            address::MHARTID => self.hart_identifier,
            c if c >= address::MHPMCOUNTER3 && c <= address::MHPMCOUNTER31 => {
                self.hpm_counters[usize::from(csr - address::MHPMCOUNTER3)]
            }
            c if c >= address::MHPMCOUNTER3H && c <= address::MHPMCOUNTER31H => {
                self.high(self.hpm_counters[usize::from(csr - address::MHPMCOUNTER3H)])?
            }
            c if c >= address::MHPMEVENT3 && c <= address::MHPMEVENT31 => {
                self.hpm_events[usize::from(csr - address::MHPMEVENT3)]
            }
            address::MIDELEG if self.supervisor => self.mideleg,
            address::MIE => self.mie,
            address::MINSTRET => self.minstret,
            address::MINSTRETH => self.high(self.minstret)?,
            address::MIP => self.pending_interrupts(),
            address::MISA => self.misa,
            address::MSCRATCH => self.mscratch,
            address::MSECCFG => 0,
            address::MSECCFGH | address::MSTATUSH => self.high(0)?,
            address::MSTATUS => self.read_machine_status(),
            address::MTVAL => self.mtval,
            address::MTVEC => self.mtvec,
            c if c >= address::PMPADDR0 && c <= address::PMPADDR63 => self
                .physical_memory_protection
                .read_address(usize::from(csr - address::PMPADDR0)),
            c if c >= address::PMPCFG0 && c <= address::PMPCFG15 => self
                .physical_memory_protection
                .read_configuration(usize::from(csr - address::PMPCFG0))?,
            address::SATP if self.supervisor => {
                if privilege == Privilege::Supervisor && self.mstatus & status::TVM != 0 {
                    return None;
                }
                self.satp
            }
            address::SCAUSE if self.supervisor => self.scause,
            address::SCOUNTEREN if self.supervisor => self.scounteren,
            address::SENVCFG if self.supervisor => self.senvcfg,
            address::SEPC if self.supervisor => self.read_exception_program_counter(self.sepc),
            address::SIE if self.supervisor => self.mie & self.mideleg,
            address::SIP if self.supervisor => self.pending_interrupts() & self.mideleg,
            address::SSCRATCH if self.supervisor => self.sscratch,
            address::SSTATUS if self.supervisor => {
                self.read_machine_status() & self.supervisor_status_mask()
            }
            address::STIMECMP if self.check_stimecmp_access(privilege) => self.stimecmp,
            address::STIMECMPH if self.check_stimecmp_access(privilege) => {
                self.high(self.stimecmp)?
            }
            address::STVAL if self.supervisor => self.stval,
            address::STVEC if self.supervisor => self.stvec,
            address::VSTART if self.is_vector_enabled() => self.vstart,
            address::VXSAT if self.is_vector_enabled() => self.vxsat & 1,
            address::VXRM if self.is_vector_enabled() => self.vxrm & 3,
            address::VCSR if self.is_vector_enabled() => ((self.vxrm & 3) << 1) | (self.vxsat & 1),
            address::VL if self.is_vector_enabled() => self.vl,
            address::VTYPE if self.is_vector_enabled() => self.vtype,
            address::VLENB if self.is_vector_enabled() => self.vlenb,
            address::DCSR | address::DPC | address::DSCRATCH0 | address::DSCRATCH1
                if self.debug_mode =>
            {
                self.debug.as_ref()?.read(csr)?
            }
            _ => self.triggers.as_ref()?.read(csr)?,
        };
        Some(self.xlen.unsigned(value))
    }

    pub fn rounding_mode(&self) -> u64 {
        self.fcsr >> 5
    }

    pub fn time(&self) -> u64 {
        (self.cycle / self.cycles_per_tick.max(1)).wrapping_add(self.time_offset)
    }

    pub fn trigger_context(&self) -> TriggerContext {
        let asid = match self.xlen {
            Xlen::Rv32 => (self.satp >> 22) & 0x1ff,
            Xlen::Rv64 => (self.satp >> 44) & 0xffff,
        };
        let (machine_trigger_enable, uses_tcontrol) = match self.triggers.as_ref() {
            Some(triggers) => (triggers.machine_trigger_enable, triggers.uses_tcontrol),
            None => (false, false),
        };
        TriggerContext {
            asid,
            machine_trigger_enable,
            medeleg: self.medeleg,
            mstatus: self.mstatus,
            uses_tcontrol,
        }
    }

    pub fn write(&mut self, csr: u16, value: u64, privilege: Privilege) -> bool {
        if Csrs::minimum_privilege(csr).bits() > privilege.bits() || csr >> 10 == 3 {
            return false;
        }
        let xlen = self.xlen;
        let value = xlen.unsigned(value);
        match csr {
            address::FCSR if self.is_float_enabled() => self.write_float_control(value & 0xff),
            address::FFLAGS if self.is_float_enabled() => {
                self.write_float_control((self.fcsr & !0x1f) | (value & 0x1f));
            }
            address::FRM if self.is_float_enabled() => {
                self.write_float_control((self.fcsr & 0x1f) | ((value & 7) << 5));
            }
            address::MCAUSE => self.mcause = value,
            address::MCOUNTEREN if self.user => self.mcounteren = value & 0xffff_ffff,
            address::MCOUNTINHIBIT => self.mcountinhibit = value & 0xffff_fffd,
            address::MCYCLE => self.mcycle = set_low(xlen, self.mcycle, value),
            address::MCYCLEH if xlen == Xlen::Rv32 => self.mcycle = set_high(self.mcycle, value),
            address::MEDELEG if self.supervisor => {
                let uses_tcontrol = match self.triggers.as_ref() {
                    Some(triggers) => triggers.uses_tcontrol,
                    None => false,
                };
                let breakpoint = if uses_tcontrol {
                    !(1 << ExceptionCause::Breakpoint.code())
                } else {
                    u64::MAX
                };
                let mut delegable = 0xb3ffu64;
                if self.y && xlen == Xlen::Rv64 {
                    delegable |= (1u64 << ExceptionCause::CheriInstructionAccess.code())
                        | (1u64 << ExceptionCause::CheriLoadAccess.code())
                        | (1u64 << ExceptionCause::CheriStoreAccess.code())
                        | (1u64 << ExceptionCause::CheriLoadPageFault.code())
                        | (1u64 << ExceptionCause::CheriStorePageFault.code());
                }
                self.medeleg = set_low(xlen, self.medeleg, value) & delegable & breakpoint;
            }
            address::MEDELEGH if self.supervisor && xlen == Xlen::Rv32 => {}
            address::MENVCFG if self.user => {
                let mask = self.machine_environment_mask();
                self.menvcfg = (set_low(xlen, self.menvcfg, value) & mask) | self.environment_fixed;
            }
            address::MENVCFGH if self.user && xlen == Xlen::Rv32 => {
                let mask = self.machine_environment_mask();
                self.menvcfg = (set_high(self.menvcfg, value) & mask) | self.environment_fixed;
            }
            address::MEPC => self.mepc = value & !1,
            c if c >= address::MHPMCOUNTER3 && c <= address::MHPMCOUNTER31 => {
                let index = usize::from(csr - address::MHPMCOUNTER3);
                self.hpm_counters[index] = set_low(xlen, self.hpm_counters[index], value);
            }
            c if c >= address::MHPMCOUNTER3H
                && c <= address::MHPMCOUNTER31H
                && xlen == Xlen::Rv32 =>
            {
                let index = usize::from(csr - address::MHPMCOUNTER3H);
                self.hpm_counters[index] = set_high(self.hpm_counters[index], value);
            }
            c if c >= address::MHPMEVENT3 && c <= address::MHPMEVENT31 => {
                self.hpm_events[usize::from(csr - address::MHPMEVENT3)] = value;
            }
            address::MIDELEG if self.supervisor => self.mideleg = value & 0x222,
            address::MIE => self.mie = value & self.interrupt_enable_mask(),
            address::MINSTRET => self.minstret = set_low(xlen, self.minstret, value),
            address::MINSTRETH if xlen == Xlen::Rv32 => {
                self.minstret = set_high(self.minstret, value);
            }
            address::MIP => {
                let mut writable = if self.supervisor { 0x222 } else { 0 };
                if self.menvcfg & ENVIRONMENT_STCE != 0 {
                    writable &= !InterruptCause::SupervisorTimer.bit();
                }
                self.mip = (self.mip & !writable) | (value & writable);
            }
            address::MISA | address::MSECCFG => {}
            address::MSECCFGH | address::MSTATUSH if xlen == Xlen::Rv32 => {}
            address::MSCRATCH => self.mscratch = value,
            address::MSTATUS => self.write_machine_status(value),
            address::MTVAL => self.mtval = value,
            address::MTVEC => self.mtvec = Csrs::legalize_trap_vector(self.mtvec, value),
            c if c >= address::PMPADDR0 && c <= address::PMPADDR63 => self
                .physical_memory_protection
                .write_address(usize::from(csr - address::PMPADDR0), value),
            c if c >= address::PMPCFG0 && c <= address::PMPCFG15 => {
                return self
                    .physical_memory_protection
                    .write_configuration(usize::from(csr - address::PMPCFG0), value);
            }
            address::SATP if self.supervisor => {
                if privilege == Privilege::Supervisor && self.mstatus & status::TVM != 0 {
                    return false;
                }
                self.write_address_translation(value);
            }
            address::SCAUSE if self.supervisor => self.scause = value,
            address::SCOUNTEREN if self.supervisor => self.scounteren = value & 0xffff_ffff,
            address::SENVCFG if self.supervisor => {
                self.senvcfg = (value & self.environment_mask) | self.environment_fixed;
            }
            address::SEPC if self.supervisor => self.sepc = value & !1,
            address::SIE if self.supervisor => {
                self.mie = (self.mie & !self.mideleg) | (value & self.mideleg);
            }
            address::SIP if self.supervisor => {
                let writable = self.mideleg & 0x2;
                self.mip = (self.mip & !writable) | (value & writable);
            }
            address::SSCRATCH if self.supervisor => self.sscratch = value,
            address::SSTATUS if self.supervisor => {
                let mask = self.supervisor_status_mask();
                self.write_machine_status((self.mstatus & !mask) | (value & mask));
            }
            address::STIMECMP if self.check_stimecmp_access(privilege) => {
                self.stimecmp = set_low(xlen, self.stimecmp, value);
            }
            address::STIMECMPH if self.check_stimecmp_access(privilege) && xlen == Xlen::Rv32 => {
                self.stimecmp = set_high(self.stimecmp, value);
            }
            address::STVAL if self.supervisor => self.stval = value,
            address::STVEC if self.supervisor => {
                self.stvec = Csrs::legalize_trap_vector(self.stvec, value);
            }
            address::VSTART if self.is_vector_enabled() => {
                self.vstart = value;
                self.mstatus |= status::VS;
            }
            address::VXSAT if self.is_vector_enabled() => {
                self.vxsat = value & 1;
                self.mstatus |= status::VS;
            }
            address::VXRM if self.is_vector_enabled() => {
                self.vxrm = value & 3;
                self.mstatus |= status::VS;
            }
            address::VCSR if self.is_vector_enabled() => {
                self.vxsat = value & 1;
                self.vxrm = (value >> 1) & 3;
                self.mstatus |= status::VS;
            }
            address::DCSR | address::DPC | address::DSCRATCH0 | address::DSCRATCH1
                if self.debug_mode =>
            {
                let compressed = self.compressed;
                return match self.debug.as_mut() {
                    Some(debug) => debug.write(csr, value, compressed),
                    None => false,
                };
            }
            _ => {
                return match self.triggers.as_mut() {
                    Some(triggers) => triggers.write(csr, value),
                    None => false,
                };
            }
        }
        true
    }

    fn check_counter_enable(&self, index: u16, privilege: Privilege) -> Option<()> {
        let bit = 1u64 << index;
        let allowed = match privilege {
            Privilege::Machine => true,
            Privilege::Supervisor => self.mcounteren & bit != 0,
            Privilege::User => {
                self.mcounteren & bit != 0 && (!self.supervisor || self.scounteren & bit != 0)
            }
        };
        if allowed { Some(()) } else { None }
    }

    fn is_float_enabled(&self) -> bool {
        (self.float && self.mstatus & status::FS != 0) || self.float_in_integers
    }

    pub fn is_vector_enabled(&self) -> bool {
        self.vector && self.mstatus & status::VS != 0
    }

    fn legalize_trap_vector(old: u64, value: u64) -> u64 {
        let mode = if value & 3 >= 2 { old & 3 } else { value & 3 };
        (value & !3) | mode
    }

    fn minimum_privilege(csr: u16) -> Privilege {
        match (csr >> 8) & 3 {
            0 => Privilege::User,
            1 | 2 => Privilege::Supervisor,
            _ => Privilege::Machine,
        }
    }

    fn read_exception_program_counter(&self, value: u64) -> u64 {
        if self.compressed { value } else { value & !3 }
    }

    fn read_machine_status(&self) -> u64 {
        let dirty = self.mstatus & status::FS == status::FS
            || self.mstatus & status::XS == status::XS
            || self.mstatus & status::VS == status::VS;
        let mut value = self.mstatus;
        if dirty {
            value |= 1 << (self.xlen.bits() - 1);
        }
        value
    }

    fn supervisor_status_mask(&self) -> u64 {
        let mut mask = status::SIE
            | status::SPIE
            | status::SPP
            | status::FS
            | status::VS
            | status::XS
            | status::SUM
            | status::MXR;
        if self.xlen == Xlen::Rv64 {
            mask |= 3 << status::UXL_SHIFT;
            if self.y {
                mask |= status::YRGE | status::SYRG | status::UYRG;
            }
        }
        mask
    }

    fn write_address_translation(&mut self, value: u64) {
        match self.xlen {
            Xlen::Rv32 => self.satp = value,
            Xlen::Rv64 => {
                let mode = value >> 60;
                if mode == 0 || mode == 8 || mode == 9 || mode == 10 {
                    self.satp = value;
                }
            }
        }
    }

    fn write_float_control(&mut self, value: u64) {
        self.fcsr = value;
        if !self.float_in_integers {
            self.mstatus |= status::FS;
        }
    }

    fn write_machine_status(&mut self, value: u64) {
        let mut writable = status::MIE | status::MPIE | status::MPP;
        if self.supervisor {
            writable |= status::SIE
                | status::SPIE
                | status::SPP
                | status::SUM
                | status::MXR
                | status::TVM
                | status::TSR;
        }
        if self.user {
            writable |= status::MPRV | status::TW;
        }
        if (self.float || self.supervisor) && !self.float_in_integers {
            writable |= status::FS;
        }
        if self.vector || self.supervisor {
            writable |= status::VS;
        }
        if self.y && self.xlen == Xlen::Rv64 && self.supervisor {
            writable |= status::YRGE | status::SYRG | status::UYRG;
        }
        let mut updated = (self.mstatus & !writable) | (value & writable);
        let requested = (updated & status::MPP) >> status::MPP_SHIFT;
        let legal = match Privilege::from_bits(requested) {
            Some(Privilege::Machine) => true,
            Some(Privilege::Supervisor) => self.supervisor,
            Some(Privilege::User) => self.user,
            None => false,
        };
        if !legal {
            let lowest = if self.user {
                Privilege::User
            } else {
                Privilege::Machine
            };
            updated = (updated & !status::MPP) | (lowest.bits() << status::MPP_SHIFT);
        }
        self.mstatus = updated;
    }
}

const CAUSE_SHIFT: u32 = 6;
const EBREAK_MACHINE: u64 = 1 << 15;
const EBREAK_SUPERVISOR: u64 = 1 << 13;
const EBREAK_USER: u64 = 1 << 12;
const PRIVILEGE: u64 = 3;
const STEP: u64 = 1 << 2;
const STEP_INTERRUPTS: u64 = 1 << 11;
const STOP_COUNT: u64 = 1 << 10;
const STOP_TIME: u64 = 1 << 9;
const VERSION: u64 = 4;
const VERSION_SHIFT: u32 = 28;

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
    supervisor: bool,
    user: bool,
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

#[derive(Clone, Eq, PartialEq)]
pub struct CapabilityRegisters {
    pub ibex_cpuctrlsts: u64,
    pub ibex_secureseed: u64,
    pub mepcc: Capability,
    pub mscratchc: Capability,
    pub mshwm: u64,
    pub mshwmb: u64,
    pub mtcc: Capability,
    pub mtdc: Capability,
    pub pcc: Capability,
}

impl CapabilityRegisters {
    pub const BLANK: CapabilityRegisters = CapabilityRegisters {
        ibex_cpuctrlsts: 0,
        ibex_secureseed: 0,
        mepcc: CHERIOT_NULL,
        mscratchc: CHERIOT_NULL,
        mshwm: 0,
        mshwmb: 0,
        mtcc: CHERIOT_NULL,
        mtdc: CHERIOT_NULL,
        pcc: CHERIOT_NULL,
    };

    pub fn new() -> CapabilityRegisters {
        CapabilityRegisters {
            ibex_cpuctrlsts: 0,
            ibex_secureseed: 0,
            mepcc: Capability::executable_root(),
            mscratchc: Capability::sealing_root(),
            mshwm: 0,
            mshwmb: 0,
            mtcc: Capability::executable_root(),
            mtdc: Capability::memory_root(),
            pcc: Capability::executable_root(),
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct FetchWindow {
    pub base: u64,
    pub metadata: u64,
    pub top: u128,
}

#[derive(Clone, Eq, PartialEq)]
pub struct YRegisters {
    pub ddc: Y128,
    pub fetch_window: Option<FetchWindow>,
    pub mepc: Y128,
    pub mscratch: Y128,
    pub mtidc: Y128,
    pub mtvec: Y128,
    pub pcc: Y128,
    pub sepc: Y128,
    pub sscratch: Y128,
    pub stidc: Y128,
    pub stvec: Y128,
    pub utidc: Y128,
}

impl YRegisters {
    pub const BLANK: YRegisters = YRegisters {
        ddc: Y_NULL,
        fetch_window: None,
        mepc: Y_NULL,
        mscratch: Y_NULL,
        mtidc: Y_NULL,
        mtvec: Y_NULL,
        pcc: Y_NULL,
        sepc: Y_NULL,
        sscratch: Y_NULL,
        stidc: Y_NULL,
        stvec: Y_NULL,
        utidc: Y_NULL,
    };

    pub fn new(entry: u64, zyhybrid: bool) -> YRegisters {
        let root = if zyhybrid {
            Y128::root()
        } else {
            Y128::root().with_mode(PointerMode::Capability)
        };
        YRegisters {
            ddc: root,
            fetch_window: None,
            mepc: root,
            mscratch: Y128::null(),
            mtidc: Y128::null(),
            mtvec: root,
            pcc: Y128 {
                address: entry,
                metadata: root.metadata,
                tag: root.tag,
            },
            sepc: root,
            sscratch: Y128::null(),
            stidc: Y128::null(),
            stvec: root,
            utidc: Y128::null(),
        }
    }
}

fn flag_bit(flag: bool, mask: u64) -> u64 {
    if flag { mask } else { 0 }
}

const CHERIOT_NULL: Capability = Capability {
    access_system_registers: false,
    address: 0,
    base_mantissa: 0,
    execute: false,
    exponent: 0,
    global: false,
    load: false,
    load_global: false,
    load_mutable: false,
    load_store_capability: false,
    object_type: 0,
    reserved: false,
    seal: false,
    store: false,
    store_local: false,
    tag: false,
    top_mantissa: 0,
    unseal: false,
    user0: false,
};

const Y_NULL: Y128 = Y128 {
    address: 0,
    metadata: 0,
    tag: false,
};

fn set_low(xlen: Xlen, old: u64, value: u64) -> u64 {
    if xlen == Xlen::Rv32 {
        (old & !0xffff_ffff) | value
    } else {
        value
    }
}

fn set_high(old: u64, value: u64) -> u64 {
    (old & 0xffff_ffff) | (value << 32)
}
