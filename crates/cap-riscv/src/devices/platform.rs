// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::devices::DeviceModel;
use crate::devices::MappedDevice;
use crate::devices::clint::Clint;
use crate::devices::plic::Plic;
use crate::devices::test_device::TestDevice;
use crate::devices::uart16550::Uart16550;
use crate::error::Error;
use crate::error::Phrase;
use crate::isa::Xlen;
use crate::machine::bus::Bus;
use crate::machine::memory::Memory;

pub const CLINT: u64 = 0x0200_0000;
pub const PLIC: u64 = 0x0c00_0000;
pub const RAM: u64 = 0x8000_0000;
pub const TEST: u64 = 0x0010_0000;
pub const UART: u64 = 0x1000_0000;
pub const UART_INTERRUPT: u32 = 10;

pub fn build(
    bus: &mut Bus,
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
    if RAM.saturating_add(memory) > physical_limit {
        let mut text = Phrase::new();
        text.decimal(memory);
        text.add(b" bytes of RAM at ");
        text.hex(RAM);
        text.add(b" do not fit the physical address space");
        return Err(Error::refused(text.bytes()));
    }
    bus.build(Memory::create(RAM, memory, granule)?, physical_limit);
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
    Ok(())
}
