// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::isa::Privilege;
use crate::isa::Xlen;
use crate::machine::EndReason;
use crate::machine::bus::Bus;
use crate::machine::csr::ENVIRONMENT_CAPABILITIES;
use crate::machine::csr::ENVIRONMENT_PBMTE;
use crate::machine::csr::ENVIRONMENT_STCE;
use crate::machine::hart::Hart;
use crate::machine::status;
use crate::machine::trap::ExceptionCause;
use crate::machine::trap::InterruptCause;
use cap_common_riscv::capability::y::Capability as Y128;
use cap_common_riscv::capability::y::PointerMode;

pub const DEFAULT_CMDLINE: &[u8] = b"earlycon=sbi console=ttyS0";

pub const SBI_SUCCESS: u64 = 0;
pub const SBI_ERR_FAILED: u64 = (-1i64) as u64;
pub const SBI_ERR_NOT_SUPPORTED: u64 = (-2i64) as u64;
pub const SBI_ERR_INVALID_PARAM: u64 = (-3i64) as u64;
pub const SBI_ERR_INVALID_ADDRESS: u64 = (-5i64) as u64;
pub const SBI_ERR_ALREADY_AVAILABLE: u64 = (-6i64) as u64;

pub const EID_LEGACY_SET_TIMER: u64 = 0x00;
pub const EID_LEGACY_CONSOLE_PUTCHAR: u64 = 0x01;
pub const EID_LEGACY_CONSOLE_GETCHAR: u64 = 0x02;
pub const EID_LEGACY_CLEAR_IPI: u64 = 0x03;
pub const EID_LEGACY_SEND_IPI: u64 = 0x04;
pub const EID_LEGACY_REMOTE_FENCE_I: u64 = 0x05;
pub const EID_LEGACY_REMOTE_SFENCE_VMA: u64 = 0x06;
pub const EID_LEGACY_REMOTE_SFENCE_VMA_ASID: u64 = 0x07;
pub const EID_LEGACY_SHUTDOWN: u64 = 0x08;

pub const EID_BASE: u64 = 0x10;
pub const EID_TIME: u64 = 0x5449_4d45;
pub const EID_IPI: u64 = 0x0073_5049;
pub const EID_RFNC: u64 = 0x5246_4e43;
pub const EID_HSM: u64 = 0x0048_534d;
pub const EID_SRST: u64 = 0x5352_5354;
pub const EID_DBCN: u64 = 0x4442_434e;

pub const SBI_SPEC_VERSION: u64 = 0x0200_0000;
pub const SBI_IMPL_ID: u64 = 0x0043_4150;
pub const SBI_IMPL_VERSION: u64 = 1;

const HSM_STARTED: u64 = 0;
const HSM_STOPPED: u64 = 1;

pub fn boot_setup(harts: &mut [Hart], hart_count: usize, bus: &mut Bus, xlen: Xlen, dtb_addr: u64) {
    let pmp_all = match xlen {
        Xlen::Rv32 => (1u64 << 30) - 1,
        Xlen::Rv64 => (1u64 << 54) - 1,
    };
    let mut index = 0;
    while index < hart_count {
        let hart = &mut harts[index];
        hart.csrs
            .physical_memory_protection
            .write_address(0, pmp_all);
        hart.csrs
            .physical_memory_protection
            .write_configuration(0, 0x1f);

        let mut medeleg: u64 =
            0xb3ff & !(1u64 << ExceptionCause::EnvironmentCallFromSupervisor.code());
        if hart.y && xlen == Xlen::Rv64 {
            medeleg |= (1u64 << ExceptionCause::CheriInstructionAccess.code())
                | (1u64 << ExceptionCause::CheriLoadAccess.code())
                | (1u64 << ExceptionCause::CheriStoreAccess.code())
                | (1u64 << ExceptionCause::CheriLoadPageFault.code())
                | (1u64 << ExceptionCause::CheriStorePageFault.code());
        }
        hart.csrs.medeleg = medeleg;
        hart.csrs.mideleg = 0x222;

        let mut menvcfg = hart.csrs.menvcfg | ENVIRONMENT_STCE | ENVIRONMENT_PBMTE;
        if hart.y {
            menvcfg |= ENVIRONMENT_CAPABILITIES;
            hart.csrs.senvcfg |= ENVIRONMENT_CAPABILITIES;
        }
        hart.csrs.menvcfg = menvcfg;
        hart.csrs.mcounteren = 0x7;
        hart.csrs.scounteren = 0x7;
        hart.csrs.stimecmp = u64::MAX;
        bus.set_clint_time_compare(index, u64::MAX);

        hart.privilege = Privilege::Supervisor;
        hart.csrs.mstatus &= !(status::SIE | status::MIE);
        hart.csrs.satp = 0;

        if index == 0 {
            hart.stopped = false;
            set_int_reg(hart, 10, 0);
            set_boot_pointer(hart, 11, dtb_addr);
            if hart.y {
                let entry = hart.pc;
                hart.y_registers.pcc.address = entry;
                hart.y_registers.fetch_window = None;
            }
        } else {
            hart.stopped = true;
        }
        index += 1;
    }
}

fn set_int_reg(hart: &mut Hart, reg: usize, value: u64) {
    hart.registers[reg] = hart.xlen.normalize(value);
    hart.metadata[reg] = 0;
    hart.tags &= !(1 << reg);
}

fn set_boot_pointer(hart: &mut Hart, reg: usize, address: u64) {
    if hart.y {
        let root = if hart.zyhybrid {
            Y128::root()
        } else {
            Y128::root().with_mode(PointerMode::Capability)
        };
        let cap = root.set_address_checked(address, false);
        hart.registers[reg] = cap.address;
        hart.metadata[reg] = cap.metadata;
        if cap.tag {
            hart.tags |= 1 << reg;
        } else {
            hart.tags &= !(1 << reg);
        }
    } else {
        set_int_reg(hart, reg, address);
    }
}

fn set_timer(hart: &mut Hart, hart_index: usize, bus: &mut Bus, stime: u64) {
    hart.csrs.stimecmp = stime;
    hart.csrs.mip &= !InterruptCause::SupervisorTimer.bit();
    bus.set_clint_time_compare(hart_index, stime);
}

fn send_ipi(harts: &mut [Hart], hart_count: usize, xlen: Xlen, mask: u64, base: u64) {
    let ssip = InterruptCause::SupervisorSoftware.bit();
    let broadcast = match xlen {
        Xlen::Rv32 => (base & 0xffff_ffff) == 0xffff_ffff,
        Xlen::Rv64 => base == u64::MAX,
    };
    if broadcast {
        let mut index = 0;
        while index < hart_count {
            if !harts[index].stopped {
                harts[index].csrs.mip |= ssip;
                harts[index].waiting_until = None;
            }
            index += 1;
        }
        return;
    }
    let width = xlen.bits();
    let mut bit = 0u32;
    while bit < width {
        if (mask >> bit) & 1 != 0 {
            let target = base.wrapping_add(u64::from(bit));
            if (target as usize) < hart_count {
                let h = target as usize;
                harts[h].csrs.mip |= ssip;
                harts[h].waiting_until = None;
            }
        }
        bit += 1;
    }
}

fn probe_extension(eid: u64) -> u64 {
    match eid {
        EID_LEGACY_SET_TIMER
        | EID_LEGACY_CONSOLE_PUTCHAR
        | EID_LEGACY_CONSOLE_GETCHAR
        | EID_LEGACY_CLEAR_IPI
        | EID_LEGACY_SEND_IPI
        | EID_LEGACY_REMOTE_FENCE_I
        | EID_LEGACY_REMOTE_SFENCE_VMA
        | EID_LEGACY_REMOTE_SFENCE_VMA_ASID
        | EID_LEGACY_SHUTDOWN
        | EID_BASE
        | EID_TIME
        | EID_IPI
        | EID_RFNC
        | EID_HSM
        | EID_SRST
        | EID_DBCN => 1,
        _ => 0,
    }
}

pub fn handle_ecall(
    harts: &mut [Hart],
    hart_count: usize,
    current: usize,
    bus: &mut Bus,
    end: &mut Option<EndReason>,
) {
    let xlen = harts[current].xlen;
    let eid = xlen.unsigned(harts[current].registers[17]);
    let fid = xlen.unsigned(harts[current].registers[16]);
    let a0 = xlen.unsigned(harts[current].registers[10]);
    let a1 = xlen.unsigned(harts[current].registers[11]);
    let a2 = xlen.unsigned(harts[current].registers[12]);

    let next_pc = xlen.unsigned(harts[current].pc.wrapping_add(4));
    harts[current].pc = next_pc;
    if harts[current].y {
        harts[current].y_registers.pcc.address = next_pc;
    }

    if eid <= EID_LEGACY_SHUTDOWN {
        let ret = match eid {
            EID_LEGACY_SET_TIMER => {
                let stime = match xlen {
                    Xlen::Rv32 => (a1 << 32) | (a0 & 0xffff_ffff),
                    Xlen::Rv64 => a0,
                };
                set_timer(&mut harts[current], current, bus, stime);
                SBI_SUCCESS
            }
            EID_LEGACY_CONSOLE_PUTCHAR => {
                bus.write_console_byte((a0 & 0xff) as u8);
                SBI_SUCCESS
            }
            EID_LEGACY_CONSOLE_GETCHAR => match bus.read_console_byte() {
                Some(byte) => u64::from(byte),
                None => SBI_ERR_FAILED,
            },
            EID_LEGACY_CLEAR_IPI => {
                harts[current].csrs.mip &= !InterruptCause::SupervisorSoftware.bit();
                SBI_SUCCESS
            }
            EID_LEGACY_SEND_IPI => {
                if a0 != 0 && bus.memory.contains(a0, 8) {
                    let mask = bus.memory.read(a0, if xlen == Xlen::Rv32 { 4 } else { 8 });
                    send_ipi(harts, hart_count, xlen, mask, 0);
                }
                SBI_SUCCESS
            }
            EID_LEGACY_REMOTE_FENCE_I
            | EID_LEGACY_REMOTE_SFENCE_VMA
            | EID_LEGACY_REMOTE_SFENCE_VMA_ASID => SBI_SUCCESS,
            EID_LEGACY_SHUTDOWN => {
                *end = Some(EndReason::Firmware(0));
                SBI_SUCCESS
            }
            _ => SBI_ERR_NOT_SUPPORTED,
        };
        set_int_reg(&mut harts[current], 10, ret);
        return;
    }

    let (error, value) = match eid {
        EID_BASE => match fid {
            0 => (SBI_SUCCESS, SBI_SPEC_VERSION),
            1 => (SBI_SUCCESS, SBI_IMPL_ID),
            2 => (SBI_SUCCESS, SBI_IMPL_VERSION),
            3 => (SBI_SUCCESS, probe_extension(a0)),
            4..=6 => (SBI_SUCCESS, 0),
            _ => (SBI_ERR_NOT_SUPPORTED, 0),
        },
        EID_TIME => match fid {
            0 => {
                let stime = match xlen {
                    Xlen::Rv32 => (a1 << 32) | (a0 & 0xffff_ffff),
                    Xlen::Rv64 => a0,
                };
                set_timer(&mut harts[current], current, bus, stime);
                (SBI_SUCCESS, 0)
            }
            _ => (SBI_ERR_NOT_SUPPORTED, 0),
        },
        EID_IPI => match fid {
            0 => {
                send_ipi(harts, hart_count, xlen, a0, a1);
                (SBI_SUCCESS, 0)
            }
            _ => (SBI_ERR_NOT_SUPPORTED, 0),
        },
        EID_RFNC => match fid {
            0..=6 => (SBI_SUCCESS, 0),
            _ => (SBI_ERR_NOT_SUPPORTED, 0),
        },
        EID_HSM => match fid {
            0 => {
                let target = a0 as usize;
                if a0 >= hart_count as u64 {
                    (SBI_ERR_INVALID_PARAM, 0)
                } else if !harts[target].stopped {
                    (SBI_ERR_ALREADY_AVAILABLE, 0)
                } else if !bus.memory.contains(a1, 4) {
                    (SBI_ERR_INVALID_ADDRESS, 0)
                } else {
                    let hart = &mut harts[target];
                    hart.stopped = false;
                    hart.privilege = Privilege::Supervisor;
                    hart.csrs.satp = 0;
                    hart.csrs.mstatus &= !status::SIE;
                    hart.pc = xlen.unsigned(a1);
                    if hart.y {
                        let root = if hart.zyhybrid {
                            Y128::root()
                        } else {
                            Y128::root().with_mode(PointerMode::Capability)
                        };
                        hart.y_registers.pcc = root.set_address_checked(hart.pc, false);
                        hart.y_registers.fetch_window = None;
                    }
                    set_int_reg(hart, 10, a0);
                    set_boot_pointer(hart, 11, a2);
                    hart.waiting_until = None;
                    (SBI_SUCCESS, 0)
                }
            }
            1 => {
                harts[current].stopped = true;
                (SBI_SUCCESS, 0)
            }
            2 => {
                if a0 >= hart_count as u64 {
                    (SBI_ERR_INVALID_PARAM, 0)
                } else {
                    let state = if harts[a0 as usize].stopped {
                        HSM_STOPPED
                    } else {
                        HSM_STARTED
                    };
                    (SBI_SUCCESS, state)
                }
            }
            3 => {
                if a0 == 0 {
                    (SBI_SUCCESS, 0)
                } else {
                    (SBI_ERR_NOT_SUPPORTED, 0)
                }
            }
            _ => (SBI_ERR_NOT_SUPPORTED, 0),
        },
        EID_SRST => match fid {
            0 => {
                if a0 > 2 {
                    (SBI_ERR_INVALID_PARAM, 0)
                } else {
                    *end = Some(EndReason::Firmware(0));
                    (SBI_SUCCESS, 0)
                }
            }
            _ => (SBI_ERR_NOT_SUPPORTED, 0),
        },
        EID_DBCN => match fid {
            0 => {
                if a0 == 0 {
                    (SBI_SUCCESS, 0)
                } else if xlen == Xlen::Rv64 && a2 != 0 {
                    (SBI_ERR_INVALID_ADDRESS, 0)
                } else {
                    let base = match xlen {
                        Xlen::Rv32 => (a2 << 32) | (a1 & 0xffff_ffff),
                        Xlen::Rv64 => a1,
                    };
                    if !bus.memory.contains(base, a0) {
                        (SBI_ERR_INVALID_ADDRESS, 0)
                    } else {
                        let mut buf = [0u8; 4096];
                        let mut done = 0u64;
                        while done < a0 {
                            let left = a0 - done;
                            let chunk = if left < buf.len() as u64 {
                                left as usize
                            } else {
                                buf.len()
                            };
                            let got = bus.memory.read_into(base + done, &mut buf[..chunk]);
                            if got == 0 {
                                break;
                            }
                            let mut i = 0;
                            while i < got {
                                bus.write_console_byte(buf[i]);
                                i += 1;
                            }
                            done += got as u64;
                        }
                        (SBI_SUCCESS, done)
                    }
                }
            }
            1 => {
                if a0 == 0 {
                    (SBI_SUCCESS, 0)
                } else if xlen == Xlen::Rv64 && a2 != 0 {
                    (SBI_ERR_INVALID_ADDRESS, 0)
                } else {
                    let base = match xlen {
                        Xlen::Rv32 => (a2 << 32) | (a1 & 0xffff_ffff),
                        Xlen::Rv64 => a1,
                    };
                    if !bus.memory.contains(base, a0) {
                        (SBI_ERR_INVALID_ADDRESS, 0)
                    } else {
                        let mut count = 0u64;
                        while count < a0 {
                            match bus.read_console_byte() {
                                Some(byte) => {
                                    bus.memory.write(base + count, 1, u64::from(byte));
                                    count += 1;
                                }
                                None => break,
                            }
                        }
                        (SBI_SUCCESS, count)
                    }
                }
            }
            2 => {
                bus.write_console_byte((a0 & 0xff) as u8);
                (SBI_SUCCESS, 0)
            }
            _ => (SBI_ERR_NOT_SUPPORTED, 0),
        },
        _ => (SBI_ERR_NOT_SUPPORTED, 0),
    };
    set_int_reg(&mut harts[current], 10, error);
    set_int_reg(&mut harts[current], 11, value);
}
