// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::devices::platform;
use crate::isa::Isa;
use crate::machine::core_timing::CoreTiming;
use crate::machine::protection::GUARDS;
use crate::machine::protection::GuardRegion;

use super::CapabilityKind;
use super::Timing;
use super::vector;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct MachineOptions {
    pub board: platform::Board,
    pub capabilities: CapabilityKind,
    pub clock: u64,
    pub core: CoreTiming,
    pub cycles: Option<u64>,
    pub decode_cache: bool,
    pub guards: [GuardRegion; GUARDS],
    pub guard_count: usize,
    pub harts: usize,
    pub illegal_instruction_value: bool,
    pub isa: Isa,
    pub memory: u64,
    pub quantum: u64,
    pub record: bool,
    pub sbi: bool,
    pub steps: Option<u64>,
    pub symbolize: bool,
    pub tcontrol: bool,
    pub timebase: u64,
    pub timing: Timing,
    pub trace: bool,
    pub uart_register_spacing: u64,
    pub vlen: u32,
}

impl MachineOptions {
    pub const BLANK: MachineOptions = MachineOptions {
        board: platform::Board::Default,
        capabilities: CapabilityKind::None,
        clock: 1,
        core: CoreTiming::Plain,
        cycles: None,
        decode_cache: true,
        guards: [GuardRegion::BLANK; GUARDS],
        guard_count: 0,
        harts: 1,
        illegal_instruction_value: false,
        isa: Isa::BLANK,
        memory: 0,
        quantum: 0,
        record: false,
        sbi: false,
        steps: None,
        symbolize: false,
        tcontrol: false,
        timebase: 1,
        timing: Timing::Auto,
        trace: false,
        uart_register_spacing: 1,
        vlen: vector::DEFAULT_VLEN,
    };
}
