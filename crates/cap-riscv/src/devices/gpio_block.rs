// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::number;

use crate::machine::memory::Memory;
use crate::protocol::message::Messages;
use crate::protocol::message::Stamp;
use crate::protocol::message::Value;
use crate::transport::Outbox;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct GpioBlock {
    direction: u32,
    enable: u32,
    input: u32,
    output: u32,
    pending: u32,
    pin_count: u32,
    reported: u32,
}

impl GpioBlock {
    pub const KIND: &'static [u8] = b"gpio";
    pub const SIZE: u64 = 0x1000;

    pub fn new(pin_count: u32) -> GpioBlock {
        GpioBlock {
            direction: 0,
            enable: 0,
            input: 0,
            output: 0,
            pending: 0,
            pin_count: pin_count.clamp(1, 32),
            reported: 0,
        }
    }

    fn driven(&self) -> u32 {
        self.output & self.direction & self.pin_mask()
    }

    fn pin_mask(&self) -> u32 {
        if self.pin_count >= 32 {
            u32::MAX
        } else {
            (1 << self.pin_count) - 1
        }
    }

    pub fn deadline(&self) -> Option<u64> {
        None
    }

    pub fn drain(&mut self, channel: &[u8], cycle: u64, outbox: &mut Outbox) -> bool {
        let driven = self.driven();
        let changed = driven ^ self.reported;
        if changed == 0 {
            return true;
        }
        if outbox.room() == 0 {
            return false;
        }
        let slot = outbox.send(Stamp::Count(cycle), channel, b"out");
        let mut pin = 0;
        while pin < self.pin_count {
            if changed & (1 << pin) != 0 {
                let mut name = [0u8; 4];
                let length = number::decimal(pin as u64, &mut name);
                outbox.integer(slot, &name[..length], ((driven >> pin) & 1) as u64);
            }
            pin += 1;
        }
        self.reported = driven;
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
        outbox.integer(slot, b"interrupt", interrupt as u64);
        outbox.integer(slot, b"pin-count", self.pin_count as u64);
    }

    pub fn interrupt_pending(&self) -> bool {
        self.pending & self.enable != 0
    }

    pub fn next_event(&self) -> Option<u64> {
        None
    }

    pub fn read(&mut self, offset: u64, _length: u64) -> u64 {
        let value = match offset {
            0x00 => self.output,
            0x04 => self.direction,
            0x08 => (self.input & !self.direction) | self.driven(),
            0x0c => self.enable,
            0x10 => self.pending,
            _ => 0,
        };
        (value & self.pin_mask()) as u64
    }

    pub fn receive(&mut self, messages: &Messages, slot: u16) {
        if !messages.kind(slot).is(b"in") {
            return;
        }
        let count = messages.count(slot);
        let mut index = 0;
        while index < count {
            let field = messages.field(slot, index);
            index += 1;
            let pin = match number::parse_decimal(field.name.as_bytes(), 31) {
                Some(pin) => pin as u32,
                None => continue,
            };
            let level = match field.value {
                Value::Integer(level) => level,
                _ => continue,
            };
            if pin >= self.pin_count {
                continue;
            }
            let before = (self.input >> pin) & 1;
            let after = if level != 0 { 1 } else { 0 };
            if before != after {
                self.input = (self.input & !(1 << pin)) | (after << pin);
                self.pending |= 1 << pin;
            }
        }
    }

    pub fn release(&mut self) {}

    pub fn serve(&mut self, _memory: &mut Memory, _cycle: u64) {}

    pub fn tick(&mut self, _cycle: u64) {}

    pub fn write(&mut self, offset: u64, _length: u64, value: u64) {
        let value = value as u32 & self.pin_mask();
        match offset {
            0x00 => self.output = value,
            0x04 => self.direction = value,
            0x0c => self.enable = value,
            0x10 => self.pending &= !value,
            _ => {}
        }
    }
}
