// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::capability::cheriot;

use crate::machine::memory::Memory;
use crate::protocol::message::Messages;
use crate::protocol::message::Stamp;
use crate::transport::Outbox;

const BASE: u64 = 0x00;
const TOP: u64 = 0x04;
const CONTROL: u64 = 0x08;
const EPOCH: u64 = 0x0c;
const INTERRUPT_STATUS: u64 = 0x10;
const INTERRUPT_REQUESTED: u64 = 0x14;
const CONTROL_SIGNATURE: u32 = 0x5500_0000;
const SWEEP_CYCLES: u64 = 256;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Revoker {
    base: u32,
    top: u32,
    control: u32,
    epoch: u32,
    interrupt_status: u32,
    interrupt_requested: u32,
    irq_pulse: bool,
    finish_cycle: u64,
    cycle: u64,
    ram_base: u64,
    shadow_base: u64,
}

impl Revoker {
    pub const KIND: &'static [u8] = b"revoker";
    pub const SIZE: u64 = 0x1000;

    pub fn new(ram_base: u64, shadow_base: u64) -> Revoker {
        Revoker {
            base: 0,
            top: 0,
            control: 0,
            epoch: 0,
            interrupt_status: 0,
            interrupt_requested: 0,
            irq_pulse: false,
            finish_cycle: 0,
            cycle: 0,
            ram_base,
            shadow_base,
        }
    }

    pub fn deadline(&self) -> Option<u64> {
        None
    }

    pub fn drain(&mut self, _channel: &[u8], _cycle: u64, _outbox: &mut Outbox) -> bool {
        true
    }

    pub fn give_up(&mut self) {}

    pub fn hello_count(&self) -> usize {
        1
    }

    pub fn hello(
        &self,
        _part: usize,
        channel: &[u8],
        base: u64,
        interrupt: u32,
        outbox: &mut Outbox,
    ) {
        let slot = outbox.send(Stamp::Count(0), channel, b"hello");
        outbox.integer(slot, b"at", base);
        outbox.text(slot, b"model", Revoker::KIND);
        if interrupt != 0 {
            outbox.integer(slot, b"interrupt", u64::from(interrupt));
        }
    }

    pub fn interrupt_pending(&self) -> bool {
        self.irq_pulse
    }

    pub fn next_event(&self) -> Option<u64> {
        if self.epoch & 1 != 0 {
            Some(self.finish_cycle)
        } else if self.irq_pulse {
            Some(self.cycle.saturating_add(1))
        } else {
            None
        }
    }

    pub fn read(&mut self, offset: u64, _length: u64) -> u64 {
        let value = match offset {
            BASE => self.base,
            TOP => self.top,
            CONTROL => CONTROL_SIGNATURE | (self.control & 1),
            EPOCH => self.epoch,
            INTERRUPT_STATUS => self.interrupt_status,
            INTERRUPT_REQUESTED => self.interrupt_requested,
            _ => 0,
        };
        u64::from(value)
    }

    pub fn receive(&mut self, _messages: &Messages, _slot: u16) {}

    pub fn release(&mut self) {}

    fn is_revoked(&self, memory: &Memory, granule: u64) -> bool {
        if granule < self.ram_base {
            return false;
        }
        let byte_address = self.shadow_base + ((granule - self.ram_base) >> 6);
        if !memory.contains(byte_address, 1) {
            return false;
        }
        (memory.read(byte_address, 1) >> ((granule >> 3) & 7)) & 1 != 0
    }

    fn sweep(&self, memory: &mut Memory) {
        let start = u64::from(self.base) & !7;
        let end = u64::from(self.top) & !7;
        if start >= end {
            return;
        }
        let mut addr = start;
        while addr < end {
            if memory.contains(addr, 8) && memory.read_tag(addr) {
                let low = memory.read(addr, 4);
                let high = memory.read(addr + 4, 4);
                let cap = cheriot::Capability::from_parts(true, high, low);
                if self.is_revoked(memory, cap.base()) {
                    memory.write_tag(addr, false);
                }
            }
            addr += 8;
        }
    }

    pub fn serve(&mut self, memory: &mut Memory, cycle: u64) {
        self.cycle = cycle;
        self.irq_pulse = false;
        if self.epoch & 1 != 0 && cycle >= self.finish_cycle {
            self.sweep(memory);
            self.epoch = self.epoch.wrapping_add(1);
            self.control &= !1;
            if self.interrupt_requested != 0 {
                self.interrupt_requested = 0;
                self.interrupt_status = 1;
                self.irq_pulse = true;
            }
        }
    }

    pub fn tick(&mut self, cycle: u64) {
        self.cycle = cycle;
    }

    pub fn write(&mut self, offset: u64, _length: u64, value: u64) {
        let word = value as u32;
        match offset {
            BASE => self.base = word,
            TOP => self.top = word,
            CONTROL => {
                let start = (word & 1) != 0 && (self.control & 1) == 0;
                self.control = word & 1;
                if start && (self.epoch & 1) == 0 {
                    self.epoch = self.epoch.wrapping_add(1);
                    self.finish_cycle = self.cycle.saturating_add(SWEEP_CYCLES);
                }
            }
            INTERRUPT_STATUS => {
                if (word & 1) != 0 {
                    self.interrupt_status = 0;
                }
            }
            INTERRUPT_REQUESTED => {
                if (word & 1) != 0 {
                    self.interrupt_requested = 1;
                }
            }
            _ => {}
        }
    }
}
