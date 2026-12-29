// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod capability_registers;
pub mod csrs;
pub mod debug_registers;
pub mod fetch_window;
pub mod y_registers;

use cap_common_riscv::capability::cheriot::Capability;
use cap_common_riscv::capability::y::Capability as Y128;

use crate::isa::Xlen;
pub use crate::machine::csr::capability_registers::CapabilityRegisters;
pub use crate::machine::csr::csrs::Csrs;
pub use crate::machine::csr::debug_registers::DebugRegisters;
pub use crate::machine::csr::fetch_window::FetchWindow;
pub use crate::machine::csr::y_registers::YRegisters;

pub const ENVIRONMENT_ADUE: u64 = 1 << 61;
pub const ENVIRONMENT_CAPABILITIES: u64 = 1 << 9;
pub const ENVIRONMENT_CAPABILITIES_ZCHERI: u64 = 1 << 28;
pub const ENVIRONMENT_PBMTE: u64 = 1 << 62;
pub const ENVIRONMENT_STCE: u64 = 1 << 63;

const CAUSE_SHIFT: u32 = 6;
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
const Y_NULL: Y128 = Y128 {
    address: 0,
    metadata: 0,
    tag: false,
};

fn flag_bit(flag: bool, mask: u64) -> u64 {
    if flag { mask } else { 0 }
}

fn set_high(old: u64, value: u64) -> u64 {
    (old & 0xffff_ffff) | (value << 32)
}

fn set_low(xlen: Xlen, old: u64, value: u64) -> u64 {
    if xlen == Xlen::Rv32 {
        (old & !0xffff_ffff) | value
    } else {
        value
    }
}
