// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::devices::DeviceModel;
use crate::devices::MappedDevice;
use crate::devices::clint::Clint;
use crate::devices::plic::Plic;
use crate::devices::revoker::Revoker;
use crate::devices::test_device::TestDevice;
use crate::devices::uart16550::Uart16550;
use crate::error::Error;
use crate::error::Phrase;
use crate::error::codes;
use crate::isa::Xlen;
use crate::machine::bus::Bus;
use crate::machine::memory::Memory;

pub const CLINT: u64 = 0x0200_0000;
pub const PLIC: u64 = 0x0c00_0000;
pub const RAM: u64 = 0x8000_0000;
pub const SHADOW: u64 = 0x8300_0000;
pub const TEST: u64 = 0x0010_0000;
pub const UART: u64 = 0x1000_0000;
pub const UART_INTERRUPT: u32 = 10;

pub const IBEX_CLINT: u64 = 0x1400_1000;
pub const IBEX_PLIC: u64 = 0x1000_0000;
pub const IBEX_RAM: u64 = 0x2004_0000;
pub const IBEX_REVOKER: u64 = 0x1400_0000;
pub const IBEX_REVOKER_INTERRUPT: u32 = 1;
pub const IBEX_SHADOW: u64 = 0x200f_e000;
pub const IBEX_UART: u64 = 0x8f00_b000;
pub const IBEX_MIN_MEMORY: u64 = 0x0010_0000;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Board {
    Default,
    IbexSafeSimulator,
}

impl Board {
    pub fn parse(text: &[u8]) -> Result<Board, Error> {
        if text == b"default" || text == b"sail" {
            Ok(Board::Default)
        } else if text == b"ibex-safe-simulator" || text == b"ibex" {
            Ok(Board::IbexSafeSimulator)
        } else {
            Err(Error::refused(b"unknown `--board` value")
                .with_code(codes::FLAG_VALUE)
                .with_help(b"use `default` or `ibex-safe-simulator`"))
        }
    }

    pub fn ram_base(self) -> u64 {
        match self {
            Board::Default => RAM,
            Board::IbexSafeSimulator => IBEX_RAM,
        }
    }

    pub fn shadow_base(self) -> u64 {
        match self {
            Board::Default => SHADOW,
            Board::IbexSafeSimulator => IBEX_SHADOW,
        }
    }
}

pub fn build(
    bus: &mut Bus,
    xlen: Xlen,
    memory: u64,
    granule: Option<u64>,
    harts: usize,
    cycles_per_tick: u64,
    uart_register_spacing: u64,
) -> Result<(), Error> {
    build_board(
        bus,
        Board::Default,
        xlen,
        memory,
        granule,
        harts,
        cycles_per_tick,
        uart_register_spacing,
    )
}

pub fn build_board(
    bus: &mut Bus,
    board: Board,
    xlen: Xlen,
    memory: u64,
    granule: Option<u64>,
    harts: usize,
    cycles_per_tick: u64,
    uart_register_spacing: u64,
) -> Result<(), Error> {
    let physical_limit = match xlen {
        Xlen::Rv32 => 1u64 << 32,
        Xlen::Rv64 => 1u64 << 56,
    };
    let ram_base = board.ram_base();
    let shadow_base = board.shadow_base();
    let ram_size = match board {
        Board::Default => memory,
        Board::IbexSafeSimulator => {
            if memory < IBEX_MIN_MEMORY {
                IBEX_MIN_MEMORY
            } else {
                memory
            }
        }
    };
    if ram_base.saturating_add(ram_size) > physical_limit {
        let mut text = Phrase::new();
        text.decimal(ram_size);
        text.add(b" bytes of RAM at ");
        text.hex(ram_base);
        text.add(b" do not fit the physical address space");
        return Err(Error::refused(text.bytes()));
    }
    bus.build(Memory::create(ram_base, ram_size, granule)?, physical_limit);
    bus.shadow_base = shadow_base;
    match board {
        Board::Default => {
            bus.attach(MappedDevice::new(
                TEST,
                b"test",
                0,
                DeviceModel::TestDevice(TestDevice::new()),
            ))?;
            bus.attach(MappedDevice::new(
                CLINT,
                b"clint",
                0,
                DeviceModel::Clint(Clint::new(harts, cycles_per_tick)),
            ))?;
            bus.attach(MappedDevice::new(
                PLIC,
                b"plic",
                0,
                DeviceModel::Plic(Plic::new(harts)),
            ))?;
            bus.attach(MappedDevice::new(
                UART,
                b"uart0",
                UART_INTERRUPT,
                DeviceModel::Uart16550(Uart16550::new(uart_register_spacing)),
            ))?;
        }
        Board::IbexSafeSimulator => {
            bus.attach(MappedDevice::new(
                IBEX_PLIC,
                b"plic",
                0,
                DeviceModel::Plic(Plic::new(harts)),
            ))?;
            bus.attach(MappedDevice::new(
                IBEX_REVOKER,
                b"revoker",
                IBEX_REVOKER_INTERRUPT,
                DeviceModel::Revoker(Revoker::new(ram_base, shadow_base)),
            ))?;
            bus.attach(MappedDevice::new(
                IBEX_CLINT,
                b"clint",
                0,
                DeviceModel::Clint(Clint::new_safe(harts, cycles_per_tick)),
            ))?;
            bus.attach(MappedDevice::new(
                IBEX_UART,
                b"uart0",
                UART_INTERRUPT,
                DeviceModel::Uart16550(Uart16550::new_safe(4)),
            ))?;
        }
    }
    Ok(())
}
