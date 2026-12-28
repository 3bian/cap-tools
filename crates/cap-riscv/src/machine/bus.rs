// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::devices::DeviceModel;
use crate::devices::MappedDevice;
use crate::error::Error;
use crate::error::Phrase;
use crate::error::codes;
use crate::machine::memory::Memory;
use crate::machine::processor::AccessKind;
use crate::machine::protection::GUARDS;
use crate::machine::protection::GuardRegion;
use crate::machine::trap::InterruptCause;
use crate::protocol::message::Messages;
use crate::protocol::sizes;
use crate::transport::Outbox;
use cap_common_riscv::capability::cheriot;
use cap_common_riscv::capability::y;

pub const DEVICES: usize = 32;
pub const STORES: usize = 16;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Granule {
    pub address: u64,
    pub metadata: u64,
    pub tag: bool,
}

#[derive(Clone, Eq, PartialEq)]
pub struct Bus {
    pub cycle: u64,
    pub deadline: Option<u64>,
    devices: [MappedDevice; DEVICES],
    device_count: usize,
    pub end_code: Option<u64>,
    guards: [GuardRegion; GUARDS],
    guard_count: usize,
    pub live: bool,
    pub memory: Memory,
    pub next_event: Option<u64>,
    pub physical_limit: u64,
    pub shadow_base: u64,
    pub stores: [(u64, u64); STORES],
    pub store_count: usize,
    pub stores_overflowed: bool,
    pub tohost: Option<u64>,
    pub touched: bool,
    pub watching_stores: bool,
}

impl Bus {
    pub const BLANK: Bus = Bus {
        cycle: 0,
        deadline: None,
        devices: [MappedDevice::EMPTY; DEVICES],
        device_count: 0,
        end_code: None,
        guards: [GuardRegion::BLANK; GUARDS],
        guard_count: 0,
        live: false,
        memory: Memory::BLANK,
        next_event: None,
        physical_limit: 0,
        shadow_base: crate::devices::platform::SHADOW,
        stores: [(0, 0); STORES],
        store_count: 0,
        stores_overflowed: false,
        tohost: None,
        touched: true,
        watching_stores: false,
    };

    pub fn build(&mut self, memory: Memory, physical_limit: u64) {
        self.release();
        self.cycle = 0;
        self.deadline = None;
        self.end_code = None;
        self.guard_count = 0;
        self.live = false;
        self.memory = memory;
        self.next_event = None;
        self.physical_limit = physical_limit;
        self.shadow_base = crate::devices::platform::SHADOW;
        self.store_count = 0;
        self.stores_overflowed = false;
        self.tohost = None;
        self.touched = true;
        self.watching_stores = false;
    }

    pub fn release(&mut self) {
        let mut index = 0;
        while index < self.device_count {
            self.devices[index].model.release();
            self.devices[index] = MappedDevice::EMPTY;
            index += 1;
        }
        self.device_count = 0;
        self.memory.release();
    }

    pub fn device_count(&self) -> usize {
        self.device_count
    }

    pub fn device(&self, index: usize) -> &MappedDevice {
        &self.devices[index]
    }

    pub fn device_mut(&mut self, index: usize) -> &mut MappedDevice {
        &mut self.devices[index]
    }

    pub fn add_guard(&mut self, guard: GuardRegion) -> Result<(), Error> {
        if self.guard_count >= GUARDS {
            let mut help = Phrase::of(&[b"a machine holds at most "]);
            help.decimal(GUARDS as u64);
            help.add(b" guard regions");
            return Err(Error::refused(b"too many `--guard` regions")
                .with_code(codes::FLAG_VALUE)
                .with_help(help.bytes()));
        }
        self.guards[self.guard_count] = guard;
        self.guard_count += 1;
        Ok(())
    }

    pub fn guard_count(&self) -> usize {
        self.guard_count
    }

    pub fn guard(&self, index: usize) -> GuardRegion {
        self.guards[index]
    }

    pub fn allows_guard(&self, address: u64, length: u64, access: AccessKind) -> bool {
        if self.guard_count == 0 {
            return true;
        }
        let mut index = 0;
        while index < self.guard_count {
            if !self.guards[index].allows(address, length, access) {
                return false;
            }
            index += 1;
        }
        true
    }

    fn refuse(kind: &[u8], base: u64, what: &[u8]) -> Phrase {
        let mut text = Phrase::of(&[b"`", kind, b"` at "]);
        text.hex(base);
        text.add(what);
        text
    }

    fn suggestion(&self, from: u64, size: u64) -> Phrase {
        match self.free_address(from, size) {
            Some(free) => {
                let mut text = Phrase::of(&[b"use `at="]);
                text.hex(free);
                text.add(b"`");
                text
            }
            None => Phrase::of(&[b"use an address outside RAM and the other devices"]),
        }
    }

    pub fn attach(&mut self, device: MappedDevice) -> Result<(), Error> {
        let kind = device.model.kind();
        if !device.base.is_multiple_of(sizes::PAGE_SIZE) {
            let below = device.base / sizes::PAGE_SIZE * sizes::PAGE_SIZE;
            let mut text = Phrase::of(&[b"`", kind, b"` attaches a device at "]);
            text.hex(device.base);
            text.add(b", which is not on a 4 KiB boundary");
            let mut help = Phrase::of(&[b"use `at="]);
            help.hex(below);
            help.add(b"` or `at=");
            help.hex(below + sizes::PAGE_SIZE);
            help.add(b"`");
            return Err(Error::refused(text.bytes()).with_help(help.bytes()));
        }
        if device.base.saturating_add(device.size) > self.physical_limit {
            let text = Bus::refuse(kind, device.base, b" is beyond the physical address space");
            return Err(Error::refused(text.bytes())
                .with_help(self.suggestion(0x1000_0000, device.size).bytes()));
        }
        if self.memory.base < device.base + device.size
            && device.base < self.memory.base + self.memory.size
        {
            let text = Bus::refuse(kind, device.base, b" is inside RAM");
            return Err(Error::refused(text.bytes())
                .with_help(self.suggestion(0x1000_0000, device.size).bytes()));
        }
        let mut index = 0;
        while index < self.device_count {
            let other = &self.devices[index];
            if other.overlaps(device.base, device.size) {
                let mut text = Bus::refuse(kind, device.base, b" overlaps `");
                text.add(other.channel.as_bytes());
                text.add(b"` at ");
                text.hex(other.base);
                return Err(Error::refused(text.bytes())
                    .with_help(self.suggestion(device.base, device.size).bytes()));
            }
            index += 1;
        }
        if self.device_count == DEVICES {
            let text = Bus::refuse(kind, device.base, b" is one device too many");
            let mut help = Phrase::of(&[b"a machine maps at most "]);
            help.decimal(DEVICES as u64);
            help.add(b" devices");
            return Err(Error::refused(text.bytes()).with_help(help.bytes()));
        }
        let mut position = self.device_count;
        self.devices[position] = device;
        self.device_count += 1;
        while position > 0 && self.devices[position - 1].base > self.devices[position].base {
            self.devices.swap(position - 1, position);
            position -= 1;
        }
        Ok(())
    }

    pub fn clock(&self) -> (u64, u64) {
        let mut index = 0;
        while index < self.device_count {
            if let DeviceModel::Clint(clint) = &self.devices[index].model {
                return (clint.cycles_per_tick(), clint.machine_time_offset());
            }
            index += 1;
        }
        (1, 0)
    }

    pub fn drain(&mut self, cycle: u64, outbox: &mut Outbox) -> bool {
        let mut index = 0;
        while index < self.device_count {
            let device = &mut self.devices[index];
            let channel = device.channel;
            if !device.model.drain(channel.as_bytes(), cycle, outbox) {
                return false;
            }
            index += 1;
        }
        true
    }

    pub fn give_up(&mut self) {
        let mut index = 0;
        while index < self.device_count {
            self.devices[index].model.give_up();
            index += 1;
        }
        self.touched = true;
        self.refresh_deadline();
    }

    pub fn hardware_interrupts(&self, hart: usize) -> u64 {
        let mut pending = 0;
        let mut index = 0;
        while index < self.device_count {
            match &self.devices[index].model {
                DeviceModel::Clint(clint) => {
                    if clint.software_pending(hart) {
                        pending |= InterruptCause::MachineSoftware.bit();
                    }
                    if clint.timer_pending(hart) {
                        pending |= InterruptCause::MachineTimer.bit();
                    }
                }
                DeviceModel::Plic(plic) => {
                    if plic.context_pending(hart * 2) {
                        pending |= InterruptCause::MachineExternal.bit();
                    }
                    if plic.context_pending(hart * 2 + 1) {
                        pending |= InterruptCause::SupervisorExternal.bit();
                    }
                }
                _ => {}
            }
            index += 1;
        }
        pending
    }

    pub fn hello_count(&self) -> usize {
        let mut count = 0;
        let mut index = 0;
        while index < self.device_count {
            let device = &self.devices[index];
            if Bus::is_channel(device.channel.as_bytes()) {
                count += device.model.hello_count();
            }
            index += 1;
        }
        count
    }

    pub fn hello(&self, n: usize, outbox: &mut Outbox) {
        let mut left = n;
        let mut index = 0;
        while index < self.device_count {
            let device = &self.devices[index];
            if Bus::is_channel(device.channel.as_bytes()) {
                let count = device.model.hello_count();
                if left < count {
                    device.model.hello(
                        left,
                        device.channel.as_bytes(),
                        device.base,
                        device.interrupt,
                        outbox,
                    );
                    return;
                }
                left -= count;
            }
            index += 1;
        }
    }

    pub fn machine_time(&self) -> u64 {
        let mut index = 0;
        while index < self.device_count {
            if let DeviceModel::Clint(clint) = &self.devices[index].model {
                return clint.machine_time();
            }
            index += 1;
        }
        0
    }

    pub fn set_clint_time_compare(&mut self, hart: usize, value: u64) {
        let mut index = 0;
        while index < self.device_count {
            if let DeviceModel::Clint(clint) = &mut self.devices[index].model {
                clint.set_time_compare(hart, value);
                self.touched = true;
                self.refresh_deadline();
                return;
            }
            index += 1;
        }
    }

    pub fn write_console_byte(&mut self, byte: u8) {
        let mut index = 0;
        while index < self.device_count {
            if let DeviceModel::Uart16550(uart) = &mut self.devices[index].model {
                uart.push_tx(byte);
                self.touched = true;
                return;
            }
            index += 1;
        }
    }

    pub fn read_console_byte(&mut self) -> Option<u8> {
        let mut index = 0;
        while index < self.device_count {
            if let DeviceModel::Uart16550(uart) = &mut self.devices[index].model {
                return uart.pop_rx();
            }
            index += 1;
        }
        None
    }

    fn find(&self, address: u64, length: u64) -> Option<usize> {
        let mut index = 0;
        while index < self.device_count {
            if self.devices[index].contains(address, length) {
                return Some(index);
            }
            index += 1;
        }
        None
    }

    pub fn read(&mut self, address: u64, length: u64) -> Option<u64> {
        if self.memory.contains(address, length) {
            return Some(self.memory.read(address, length));
        }
        let index = self.find(address, length)?;
        self.touched = true;
        let cycle = self.cycle;
        let device = &mut self.devices[index];
        device.model.tick(cycle);
        Some(device.model.read(address - device.base, length))
    }

    pub fn read_cheriot(&mut self, address: u64) -> Option<cheriot::Capability> {
        match self.read_granule(address, cheriot::GRANULE_BYTES) {
            Some(granule) => Some(cheriot::Capability::from_parts(
                granule.tag,
                granule.metadata,
                granule.address,
            )),
            None => None,
        }
    }

    pub fn read_y(&mut self, address: u64) -> Option<y::Capability> {
        match self.read_granule(address, y::GRANULE_BYTES) {
            Some(granule) => Some(y::Capability::from_parts(
                granule.tag,
                granule.metadata,
                granule.address,
            )),
            None => None,
        }
    }

    fn read_granule(&mut self, address: u64, size: u64) -> Option<Granule> {
        let half = size / 2;
        if self.memory.contains(address, size) {
            return Some(Granule {
                address: self.memory.read(address, half),
                metadata: self.memory.read(address + half, half),
                tag: self.memory.read_tag(address),
            });
        }
        let low = self.read(address, half)?;
        let high = self.read(address + half, half)?;
        Some(Granule {
            address: low,
            metadata: high,
            tag: false,
        })
    }

    pub fn receive(&mut self, messages: &Messages, slot: u16) -> bool {
        let channel = messages.channel(slot);
        let text = channel.as_bytes();
        let mut index = 0;
        while index < self.device_count {
            let own = self.devices[index].channel;
            let name = own.as_bytes();
            if text.starts_with(name) && (text.len() == name.len() || text[name.len()] == b'/') {
                self.devices[index].model.receive(messages, slot);
                self.touched = true;
                self.refresh_deadline();
                return true;
            }
            index += 1;
        }
        false
    }

    pub fn tick(&mut self, cycle: u64) {
        let mut levels = [(0u32, false); DEVICES];
        let mut level_count = 0;
        let mut index = 0;
        while index < self.device_count {
            let device = &mut self.devices[index];
            device.model.tick(cycle);
            device.model.serve(&mut self.memory, cycle);
            if device.interrupt != 0 {
                levels[level_count] = (device.interrupt, device.model.interrupt_pending());
                level_count += 1;
            }
            if let DeviceModel::TestDevice(test) = &mut device.model
                && let Some(code) = test.end_code.take()
            {
                self.end_code = Some(code);
            }
            if let DeviceModel::Uart16550(uart) = &mut device.model
                && let Some(code) = uart.end_code.take()
            {
                self.end_code = Some(code);
            }
            index += 1;
        }
        index = 0;
        while index < self.device_count {
            if let DeviceModel::Plic(plic) = &mut self.devices[index].model {
                let mut level = 0;
                while level < level_count {
                    plic.set_level(levels[level].0, levels[level].1);
                    level += 1;
                }
            }
            index += 1;
        }
        self.refresh_deadline();
    }

    fn note_store(&mut self, first: u64, last: u64) {
        if !self.watching_stores {
            return;
        }
        if self.store_count == STORES {
            self.stores_overflowed = true;
            return;
        }
        self.stores[self.store_count] = (first, last);
        self.store_count += 1;
    }

    pub fn write(&mut self, address: u64, length: u64, value: u64) -> bool {
        if self.memory.contains(address, length) {
            self.memory.write(address, length, value);
            self.note_store(address, address + length - 1);
            if self.tohost == Some(address) && value & 1 == 1 {
                self.end_code = Some(value >> 1);
            }
            return true;
        }
        let index = match self.find(address, length) {
            Some(index) => index,
            None => return false,
        };
        let cycle = self.cycle;
        let device = &mut self.devices[index];
        device.model.tick(cycle);
        device.model.write(address - device.base, length, value);
        self.touched = true;
        if let DeviceModel::TestDevice(test) = &mut device.model
            && let Some(code) = test.end_code.take()
        {
            self.end_code = Some(code);
        }
        if let DeviceModel::Uart16550(uart) = &mut device.model
            && let Some(code) = uart.end_code.take()
        {
            self.end_code = Some(code);
        }
        self.refresh_deadline();
        true
    }

    pub fn write_cheriot(&mut self, address: u64, value: cheriot::Capability) -> bool {
        let granule = Granule {
            address: value.address as u64,
            metadata: value.metadata(),
            tag: value.tag,
        };
        self.write_granule(address, cheriot::GRANULE_BYTES, granule)
    }

    pub fn write_y(&mut self, address: u64, value: y::Capability) -> bool {
        let granule = Granule {
            address: value.address,
            metadata: value.metadata,
            tag: value.tag,
        };
        self.write_granule(address, y::GRANULE_BYTES, granule)
    }

    fn write_granule(&mut self, address: u64, size: u64, value: Granule) -> bool {
        let half = size / 2;
        if self.memory.contains(address, size) {
            self.memory.write(address, half, value.address);
            self.memory.write(address + half, half, value.metadata);
            self.memory.write_tag(address, value.tag);
            self.note_store(address, address + size - 1);
            return true;
        }
        self.write(address, half, value.address) && self.write(address + half, half, value.metadata)
    }

    fn page_up(value: u64) -> u64 {
        value.div_ceil(sizes::PAGE_SIZE) * sizes::PAGE_SIZE
    }

    fn free_address(&self, from: u64, size: u64) -> Option<u64> {
        let mut candidate = Bus::page_up(from);
        while candidate.saturating_add(size) <= self.physical_limit {
            let in_memory = self.memory.base < candidate + size
                && candidate < self.memory.base + self.memory.size;
            let mut overlapping = None;
            let mut index = 0;
            while index < self.device_count {
                if self.devices[index].overlaps(candidate, size) {
                    overlapping = Some(index);
                    break;
                }
                index += 1;
            }
            match overlapping {
                Some(other) => {
                    candidate = Bus::page_up(self.devices[other].base + self.devices[other].size)
                }
                None if in_memory => candidate = Bus::page_up(self.memory.base + self.memory.size),
                None => return Some(candidate),
            }
        }
        None
    }

    fn is_channel(channel: &[u8]) -> bool {
        !(channel == b"clint" || channel == b"plic" || channel == b"test")
    }

    fn refresh_deadline(&mut self) {
        let mut deadline: Option<u64> = None;
        let mut next_event: Option<u64> = None;
        let mut index = 0;
        while index < self.device_count {
            let model = &self.devices[index].model;
            if let Some(due) = model.deadline() {
                deadline = match deadline {
                    Some(earlier) if earlier <= due => Some(earlier),
                    _ => Some(due),
                };
            }
            if let Some(event) = model.next_event()
                && (!self.live || event > self.cycle)
            {
                next_event = match next_event {
                    Some(earlier) if earlier <= event => Some(earlier),
                    _ => Some(event),
                };
            }
            index += 1;
        }
        self.deadline = deadline;
        self.next_event = next_event;
    }
}
