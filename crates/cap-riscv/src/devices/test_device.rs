// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::devices;
use crate::machine::memory::Memory;
use crate::protocol::message::Messages;
use crate::transport::Outbox;

const FAIL: u64 = 0x3333;
const PASS: u64 = 0x5555;
const RESET: u64 = 0x7777;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct TestDevice {
    pub end_code: Option<u64>,
    pub reset_requested: bool,
}

impl TestDevice {
    pub const KIND: &'static [u8] = b"test";
    pub const SIZE: u64 = 0x1000;

    pub fn new() -> TestDevice {
        TestDevice {
            end_code: None,
            reset_requested: false,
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
        _interrupt: u32,
        outbox: &mut Outbox,
    ) {
        devices::hello(channel, base, TestDevice::KIND, outbox);
    }

    pub fn interrupt_pending(&self) -> bool {
        false
    }

    pub fn next_event(&self) -> Option<u64> {
        None
    }

    pub fn read(&mut self, _offset: u64, _length: u64) -> u64 {
        0
    }

    pub fn receive(&mut self, _messages: &Messages, _slot: u16) {}

    pub fn release(&mut self) {}

    pub fn serve(&mut self, _memory: &mut Memory, _cycle: u64) {}

    pub fn tick(&mut self, _cycle: u64) {}

    pub fn write(&mut self, offset: u64, _length: u64, value: u64) {
        if offset != 0 {
            return;
        }
        match value & 0xffff {
            FAIL => self.end_code = Some((value >> 16) & 0xffff),
            PASS => self.end_code = Some(0),
            RESET => self.reset_requested = true,
            _ => {}
        }
    }
}
