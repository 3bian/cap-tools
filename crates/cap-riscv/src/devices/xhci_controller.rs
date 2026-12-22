// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::devices;
use crate::machine::memory::Memory;
use crate::protocol::message::Messages;
use crate::transport::Outbox;

const REGISTER_COUNT: usize = 256;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct XhciController {
    registers: [u32; REGISTER_COUNT],
}

impl XhciController {
    pub const KIND: &'static [u8] = b"usb-host";
    pub const SIZE: u64 = 0x1000;

    pub fn new() -> XhciController {
        XhciController {
            registers: [0; REGISTER_COUNT],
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
        let slot = devices::hello(channel, base, XhciController::KIND, outbox);
        outbox.integer(slot, b"interrupt", interrupt as u64);
    }

    pub fn interrupt_pending(&self) -> bool {
        false
    }

    pub fn next_event(&self) -> Option<u64> {
        None
    }

    pub fn read(&mut self, offset: u64, _length: u64) -> u64 {
        let index = (offset / 4) as usize;
        if index < REGISTER_COUNT {
            self.registers[index] as u64
        } else {
            0
        }
    }

    pub fn receive(&mut self, _messages: &Messages, _slot: u16) {}

    pub fn release(&mut self) {}

    pub fn serve(&mut self, _memory: &mut Memory, _cycle: u64) {}

    pub fn tick(&mut self, _cycle: u64) {}

    pub fn write(&mut self, offset: u64, _length: u64, value: u64) {
        let index = (offset / 4) as usize;
        if index < REGISTER_COUNT {
            self.registers[index] = value as u32;
        }
    }
}
