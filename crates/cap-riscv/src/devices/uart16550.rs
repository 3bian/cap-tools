// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::devices;
use crate::devices::byte_queue::ByteQueue;
use crate::machine::memory::Memory;
use crate::protocol::message::Messages;
use crate::protocol::message::Stamp;
use crate::transport::Outbox;

const DIVISOR_LATCH_ACCESS: u8 = 0x80;
const FIFO_DEPTH: usize = 16;
const INPUT_CLOCK: u64 = 1_843_200;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Uart16550 {
    configuration_changed: bool,
    divisor_latch: u16,
    pub end_code: Option<u64>,
    exit_on_high_byte: bool,
    interrupt_enable: u8,
    line_control: u8,
    modem_control: u8,
    pending_input: ByteQueue,
    receive_fifo: [u8; FIFO_DEPTH],
    receive_count: usize,
    register_spacing: u64,
    scratch: u8,
    transmit_empty_interrupt: bool,
    transmitted: ByteQueue,
}

impl Uart16550 {
    pub const KIND: &'static [u8] = b"uart";
    pub const SIZE: u64 = 0x1000;

    pub fn baud(&self) -> u64 {
        if self.divisor_latch == 0 {
            115_200
        } else {
            INPUT_CLOCK / (16 * self.divisor_latch as u64)
        }
    }

    pub fn new(register_spacing: u64) -> Uart16550 {
        Uart16550 {
            configuration_changed: false,
            divisor_latch: 0,
            end_code: None,
            exit_on_high_byte: false,
            interrupt_enable: 0,
            line_control: 0x03,
            modem_control: 0,
            pending_input: ByteQueue::EMPTY,
            receive_fifo: [0; FIFO_DEPTH],
            receive_count: 0,
            register_spacing: if register_spacing < 1 {
                1
            } else {
                register_spacing
            },
            scratch: 0,
            transmit_empty_interrupt: false,
            transmitted: ByteQueue::EMPTY,
        }
    }

    pub fn new_safe(register_spacing: u64) -> Uart16550 {
        let mut uart = Uart16550::new(register_spacing);
        uart.exit_on_high_byte = true;
        uart
    }

    fn interrupt_identification(&self) -> u8 {
        if self.interrupt_enable & 1 != 0 && self.receive_count > 0 {
            return 0xc4;
        }
        if self.interrupt_enable & 2 != 0 && self.transmit_empty_interrupt {
            return 0xc2;
        }
        0xc1
    }

    fn parity(&self) -> &'static [u8] {
        match (self.line_control >> 3) & 3 {
            1 => b"odd",
            3 => b"even",
            _ => b"none",
        }
    }

    fn register(&self, offset: u64) -> Option<u64> {
        if offset.is_multiple_of(self.register_spacing) {
            Some(offset / self.register_spacing)
        } else {
            None
        }
    }

    fn pop_fifo(&mut self) -> u8 {
        if self.receive_count == 0 {
            return 0;
        }
        let byte = self.receive_fifo[0];
        let mut index = 1;
        while index < self.receive_count {
            self.receive_fifo[index - 1] = self.receive_fifo[index];
            index += 1;
        }
        self.receive_count -= 1;
        byte
    }

    fn stop_bits(&self) -> u64 {
        if self.line_control & 4 != 0 { 2 } else { 1 }
    }

    pub fn push_tx(&mut self, byte: u8) {
        self.transmitted.push_byte(byte);
    }

    pub fn pop_rx(&mut self) -> Option<u8> {
        if self.receive_count > 0 {
            return Some(self.pop_fifo());
        }
        self.pending_input.pop()
    }

    pub fn deadline(&self) -> Option<u64> {
        None
    }

    pub fn drain(&mut self, channel: &[u8], cycle: u64, outbox: &mut Outbox) -> bool {
        if self.configuration_changed {
            if outbox.room() == 0 {
                return false;
            }
            self.configuration_changed = false;
            let slot = outbox.send(Stamp::Count(cycle), channel, b"config");
            outbox.integer(slot, b"baud", self.baud());
            outbox.integer(slot, b"bits", (self.line_control & 3) as u64 + 5);
            outbox.text(slot, b"parity", self.parity());
            outbox.integer(slot, b"stop", self.stop_bits());
        }
        while !self.transmitted.is_empty() {
            if outbox.room() == 0 {
                return false;
            }
            let slot = outbox.send(Stamp::Count(cycle), channel, b"data");
            devices::queue_into(outbox, slot, b"bytes", &mut self.transmitted);
        }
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
        let slot = devices::hello(channel, base, b"16550", outbox);
        outbox.integer(slot, b"baud", self.baud());
        outbox.integer(slot, b"bits", (self.line_control & 3) as u64 + 5);
        outbox.integer(slot, b"interrupt", interrupt as u64);
        outbox.text(slot, b"parity", self.parity());
        outbox.integer(slot, b"stop", self.stop_bits());
    }

    pub fn interrupt_pending(&self) -> bool {
        self.interrupt_identification() & 1 == 0
    }

    pub fn next_event(&self) -> Option<u64> {
        None
    }

    pub fn read(&mut self, offset: u64, _length: u64) -> u64 {
        let register = match self.register(offset) {
            Some(register) => register,
            None => return 0,
        };
        let latch = self.line_control & DIVISOR_LATCH_ACCESS != 0;
        let value = match register {
            0 if latch => self.divisor_latch as u8,
            0 => self.pop_fifo(),
            1 if latch => (self.divisor_latch >> 8) as u8,
            1 => self.interrupt_enable,
            2 => {
                let identification = self.interrupt_identification();
                if identification == 0xc2 {
                    self.transmit_empty_interrupt = false;
                }
                identification
            }
            3 => self.line_control,
            4 => self.modem_control,
            5 => 0x60 | if self.receive_count > 0 { 1 } else { 0 },
            6 => 0xb0,
            7 => self.scratch,
            _ => 0,
        };
        value as u64
    }

    pub fn receive(&mut self, messages: &Messages, slot: u16) {
        if messages.kind(slot).is(b"data") {
            devices::bytes_into(messages, slot, b"bytes", &mut self.pending_input);
        }
    }

    pub fn release(&mut self) {
        self.pending_input.release();
        self.transmitted.release();
    }

    pub fn serve(&mut self, _memory: &mut Memory, _cycle: u64) {}

    pub fn tick(&mut self, _cycle: u64) {
        while self.receive_count < FIFO_DEPTH {
            match self.pending_input.pop() {
                Some(byte) => {
                    self.receive_fifo[self.receive_count] = byte;
                    self.receive_count += 1;
                }
                None => break,
            }
        }
    }

    pub fn write(&mut self, offset: u64, _length: u64, value: u64) {
        let register = match self.register(offset) {
            Some(register) => register,
            None => return,
        };
        let byte = value as u8;
        let latch = self.line_control & DIVISOR_LATCH_ACCESS != 0;
        match register {
            0 if latch => {
                self.divisor_latch = (self.divisor_latch & 0xff00) | byte as u16;
                self.configuration_changed = true;
            }
            0 => {
                if self.exit_on_high_byte && byte >= 0x80 {
                    self.end_code = Some(u64::from(byte - 0x80));
                } else {
                    self.transmitted.push_byte(byte);
                }
                self.transmit_empty_interrupt = true;
            }
            1 if latch => {
                self.divisor_latch = (self.divisor_latch & 0x00ff) | ((byte as u16) << 8);
                self.configuration_changed = true;
            }
            1 => {
                self.interrupt_enable = byte & 0x0f;
                if byte & 2 != 0 {
                    self.transmit_empty_interrupt = true;
                }
            }
            2 => {
                if byte & 2 != 0 {
                    self.receive_count = 0;
                }
            }
            3 => {
                if self.line_control != byte {
                    self.configuration_changed = true;
                }
                self.line_control = byte;
            }
            4 => self.modem_control = byte,
            7 => self.scratch = byte,
            _ => {}
        }
    }
}
