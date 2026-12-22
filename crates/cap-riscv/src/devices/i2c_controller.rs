// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::devices;
use crate::machine::memory::Memory;
use crate::protocol::message::Messages;
use crate::protocol::message::Stamp;
use crate::protocol::message::Value;
use crate::transport::Outbox;

const TARGETS: usize = 16;
const ANSWERS: usize = 256;
const OUTGOING: usize = 16;

const ADDRESS: u64 = 0x00;
const BUSY: u32 = 1 << 0;
const COMMAND: u64 = 0x08;
const COUNT: u64 = 0x0c;
const DATA: u64 = 0x04;
const ENABLE: u64 = 0x14;
const FIFO_DEPTH: usize = 16;
const LOST: u32 = 1 << 4;
const NACK: u32 = 1 << 1;
const RECEIVE_NOT_EMPTY: u32 = 1 << 2;
const SPEED: u64 = 0x18;
const SPEEDS: [u64; 3] = [100_000, 400_000, 1_000_000];
const STATUS: u64 = 0x10;
const TEN_BIT: u16 = 1 << 15;
const TEN_BIT_MASK: u32 = 0x83ff;
const TRANSMIT_FULL: u32 = 1 << 3;

const ANSWER_ACK: u8 = 0;
const ANSWER_DATA: u8 = 1;
const ANSWER_LOST: u8 = 2;
const ANSWER_NACK: u8 = 3;

#[derive(Clone, Copy, Eq, PartialEq)]
struct Answer {
    target: u16,
    kind: u8,
    stretch: u64,
    bytes: [u8; FIFO_DEPTH],
    length: usize,
}

const NO_ANSWER: Answer = Answer {
    target: 0,
    kind: 0,
    stretch: 0,
    bytes: [0; FIFO_DEPTH],
    length: 0,
};

#[derive(Clone, Copy, Eq, PartialEq)]
struct Transaction {
    cycle: u64,
    target: u16,
    command: u32,
    bytes: [u8; FIFO_DEPTH],
    length: usize,
    count: u64,
}

const NO_TRANSACTION: Transaction = Transaction {
    cycle: 0,
    target: 0,
    command: 0,
    bytes: [0; FIFO_DEPTH],
    length: 0,
    count: 0,
};

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct I2cController {
    address: u32,
    answers: [Answer; ANSWERS],
    answer_count: usize,
    clock: u64,
    command: Option<u32>,
    count: u32,
    deadline: Option<u64>,
    enable: u32,
    held: Option<Answer>,
    interrupt_raised: bool,
    lost: bool,
    nack: bool,
    outgoing: [Transaction; OUTGOING],
    outgoing_count: usize,
    receive_fifo: [u8; FIFO_DEPTH],
    receive_count: usize,
    speed: u32,
    starting: bool,
    targets: [u16; TARGETS],
    target_count: usize,
    transmit_fifo: [u8; FIFO_DEPTH],
    transmit_count: usize,
}

fn suffix(target: u16, out: &mut [u8; 8]) -> usize {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out[0] = b'/';
    out[1] = b'0';
    out[2] = b'x';
    let (value, digits) = if target & TEN_BIT != 0 {
        (target & !TEN_BIT, 3)
    } else {
        (target, 2)
    };
    let mut index = 0;
    while index < digits {
        let shift = 4 * (digits - 1 - index);
        out[3 + index] = HEX[((value >> shift) & 0xf) as usize];
        index += 1;
    }
    3 + digits
}

impl I2cController {
    pub const KIND: &'static [u8] = b"i2c";
    pub const SIZE: u64 = 0x1000;

    pub fn add_target(&mut self, target: u16) {
        let mut at = 0;
        while at < self.target_count {
            if self.targets[at] == target {
                return;
            }
            if self.targets[at] > target {
                break;
            }
            at += 1;
        }
        if self.target_count == TARGETS {
            return;
        }
        let mut index = self.target_count;
        while index > at {
            self.targets[index] = self.targets[index - 1];
            index -= 1;
        }
        self.targets[at] = target;
        self.target_count += 1;
    }

    pub fn new(clock: u64) -> I2cController {
        I2cController {
            address: 0,
            answers: [NO_ANSWER; ANSWERS],
            answer_count: 0,
            clock,
            command: None,
            count: 0,
            deadline: None,
            enable: 0,
            held: None,
            interrupt_raised: false,
            lost: false,
            nack: false,
            outgoing: [NO_TRANSACTION; OUTGOING],
            outgoing_count: 0,
            receive_fifo: [0; FIFO_DEPTH],
            receive_count: 0,
            speed: 0,
            starting: false,
            targets: [0; TARGETS],
            target_count: 0,
            transmit_fifo: [0; FIFO_DEPTH],
            transmit_count: 0,
        }
    }

    fn has_target(&self, target: u16) -> bool {
        let mut index = 0;
        while index < self.target_count {
            if self.targets[index] == target {
                return true;
            }
            index += 1;
        }
        false
    }

    fn take_answer(&mut self, target: u16) -> Option<Answer> {
        let mut index = 0;
        while index < self.answer_count {
            if self.answers[index].target == target {
                let answer = self.answers[index];
                let mut at = index + 1;
                while at < self.answer_count {
                    self.answers[at - 1] = self.answers[at];
                    at += 1;
                }
                self.answer_count -= 1;
                return Some(answer);
            }
            index += 1;
        }
        None
    }

    fn complete(&mut self, answer: Option<Answer>) {
        let write_only = self.command == Some(1);
        match answer {
            Some(answer) if answer.kind == ANSWER_DATA && !write_only => {
                let mut index = 0;
                while index < answer.length && index < self.count as usize {
                    if self.receive_count < FIFO_DEPTH {
                        self.receive_fifo[self.receive_count] = answer.bytes[index];
                        self.receive_count += 1;
                    }
                    index += 1;
                }
            }
            Some(answer) if answer.kind == ANSWER_ACK && write_only => {}
            Some(answer) if answer.kind == ANSWER_LOST => self.lost = true,
            _ => self.nack = true,
        }
        self.command = None;
        self.deadline = None;
        self.interrupt_raised = self.enable & 1 != 0;
    }

    fn start(&mut self, cycle: u64) {
        let command = match self.command {
            Some(command) => command,
            None => {
                self.starting = false;
                return;
            }
        };
        if self.outgoing_count == OUTGOING {
            return;
        }
        self.starting = false;
        let mut transaction = NO_TRANSACTION;
        transaction.cycle = cycle;
        transaction.target = self.target();
        transaction.command = command;
        if command != 2 {
            transaction.bytes = self.transmit_fifo;
            transaction.length = self.transmit_count;
            self.transmit_count = 0;
        }
        let read = if command == 1 { 0 } else { self.count as u64 };
        transaction.count = read;
        let ten_bit = self.target() & TEN_BIT != 0;
        let address_bytes = match (ten_bit, command) {
            (false, 1) | (false, 2) => 1,
            (false, _) | (true, 1) => 2,
            (true, _) => 3,
        };
        let bits = 9 * (transaction.length as u64 + read + address_bytes) + 2;
        let speed_index = if (self.speed as usize) < SPEEDS.len() {
            self.speed as usize
        } else {
            SPEEDS.len() - 1
        };
        let speed = SPEEDS[speed_index];
        self.deadline = Some(cycle + (bits * self.clock).div_ceil(speed));
        self.lost = false;
        self.nack = false;
        self.outgoing[self.outgoing_count] = transaction;
        self.outgoing_count += 1;
    }

    fn status(&self) -> u32 {
        let mut status = 0;
        if self.command.is_some() {
            status |= BUSY;
        }
        if self.nack {
            status |= NACK;
        }
        if self.lost {
            status |= LOST;
        }
        if self.receive_count > 0 {
            status |= RECEIVE_NOT_EMPTY;
        }
        if self.transmit_count >= FIFO_DEPTH {
            status |= TRANSMIT_FULL;
        }
        status
    }

    fn target(&self) -> u16 {
        self.address as u16
    }

    pub fn deadline(&self) -> Option<u64> {
        self.deadline
    }

    pub fn next_event(&self) -> Option<u64> {
        self.deadline
    }

    pub fn drain(&mut self, channel: &[u8], _cycle: u64, outbox: &mut Outbox) -> bool {
        let mut done = 0;
        while done < self.outgoing_count {
            if outbox.room() == 0 {
                break;
            }
            let transaction = self.outgoing[done];
            done += 1;
            let mut name = [0u8; 8];
            let length = suffix(transaction.target, &mut name);
            let mut full = crate::error::Phrase::of(&[channel, &name[..length]]);
            let kind: &[u8] = match transaction.command {
                1 => b"write",
                2 => b"read",
                _ => b"write-read",
            };
            let slot = outbox.send(Stamp::Count(transaction.cycle), full.bytes(), kind);
            full.clear();
            if transaction.command != 2 {
                outbox.bytes(slot, b"bytes", &transaction.bytes[..transaction.length]);
            }
            if transaction.command != 1 {
                outbox.integer(slot, b"count", transaction.count);
            }
        }
        let mut index = done;
        while index < self.outgoing_count {
            self.outgoing[index - done] = self.outgoing[index];
            index += 1;
        }
        self.outgoing_count -= done;
        self.outgoing_count == 0
    }

    pub fn give_up(&mut self) {
        if self.deadline.is_some() {
            let held = self.held;
            self.held = None;
            self.complete(held);
        }
    }

    pub fn hello_count(&self) -> usize {
        if self.target_count == 0 {
            1
        } else {
            self.target_count
        }
    }

    pub fn hello(
        &self,
        part: usize,
        channel: &[u8],
        base: u64,
        interrupt: u32,
        outbox: &mut Outbox,
    ) {
        if self.target_count == 0 {
            let slot = devices::hello(channel, base, I2cController::KIND, outbox);
            outbox.integer(slot, b"interrupt", interrupt as u64);
            return;
        }
        let target = self.targets[part];
        let mut name = [0u8; 8];
        let length = suffix(target, &mut name);
        let full = crate::error::Phrase::of(&[channel, &name[..length]]);
        let slot = devices::hello(full.bytes(), base, I2cController::KIND, outbox);
        outbox.integer(slot, b"interrupt", interrupt as u64);
        outbox.integer(slot, b"target", target as u64);
    }

    pub fn interrupt_pending(&self) -> bool {
        self.interrupt_raised
    }

    pub fn read(&mut self, offset: u64, _length: u64) -> u64 {
        let value = match offset {
            ADDRESS => self.address,
            COUNT => self.count,
            DATA => {
                if self.receive_count == 0 {
                    0
                } else {
                    let byte = self.receive_fifo[0];
                    let mut index = 1;
                    while index < self.receive_count {
                        self.receive_fifo[index - 1] = self.receive_fifo[index];
                        index += 1;
                    }
                    self.receive_count -= 1;
                    byte as u32
                }
            }
            ENABLE => self.enable,
            SPEED => self.speed,
            STATUS => {
                self.interrupt_raised = false;
                self.status()
            }
            _ => 0,
        };
        value as u64
    }

    pub fn receive(&mut self, messages: &Messages, slot: u16) {
        let channel = messages.channel(slot);
        let text = channel.as_bytes();
        let mut at = text.len();
        let mut found = None;
        while at >= 3 {
            if &text[at - 3..at] == b"/0x" {
                found = Some(at);
                break;
            }
            at -= 1;
        }
        let start = match found {
            Some(start) => start,
            None => return,
        };
        let digits = &text[start..];
        if digits.is_empty() || digits.len() > 4 {
            return;
        }
        let mut target: u16 = 0;
        let mut index = 0;
        while index < digits.len() {
            let byte = digits[index];
            let value = match byte {
                b'0'..=b'9' => byte - b'0',
                b'a'..=b'f' => byte - b'a' + 10,
                b'A'..=b'F' => byte - b'A' + 10,
                _ => return,
            };
            target = (target << 4) | value as u16;
            index += 1;
        }
        if digits.len() == 3 {
            target |= TEN_BIT;
        }
        let kind = messages.kind(slot);
        let answer_kind = if kind.is(b"ack") {
            ANSWER_ACK
        } else if kind.is(b"data") {
            ANSWER_DATA
        } else if kind.is(b"lost") {
            ANSWER_LOST
        } else if kind.is(b"nack") {
            ANSWER_NACK
        } else {
            return;
        };
        let mut answer = NO_ANSWER;
        answer.target = target;
        answer.kind = answer_kind;
        answer.stretch = match messages.integer_of(slot, b"stretch") {
            Some(stretch) => stretch,
            None => 0,
        };
        if let Some(Value::Bytes { start, length }) = messages.find(slot, b"bytes") {
            answer.length = messages.payload(slot, start, length, 0, &mut answer.bytes);
        }
        if self.answer_count == ANSWERS {
            let mut index = 1;
            while index < ANSWERS {
                self.answers[index - 1] = self.answers[index];
                index += 1;
            }
            self.answer_count -= 1;
        }
        self.answers[self.answer_count] = answer;
        self.answer_count += 1;
    }

    pub fn release(&mut self) {}

    pub fn serve(&mut self, _memory: &mut Memory, _cycle: u64) {}

    pub fn tick(&mut self, cycle: u64) {
        if self.starting {
            self.start(cycle);
        }
        let deadline = match self.deadline {
            Some(deadline) => deadline,
            None => return,
        };
        if cycle < deadline {
            return;
        }
        if self.held.is_some() {
            let held = self.held;
            self.held = None;
            self.complete(held);
            return;
        }
        let target = self.target();
        if !self.has_target(target) {
            self.complete(None);
            return;
        }
        if let Some(answer) = self.take_answer(target) {
            if answer.stretch == 0 {
                self.complete(Some(answer));
                return;
            }
            let cycles = (answer.stretch as u128 * self.clock as u128).div_ceil(1_000_000_000);
            let cycles = if cycles > u64::MAX as u128 {
                u64::MAX
            } else {
                cycles as u64
            };
            self.deadline = Some(deadline + cycles);
            self.held = Some(answer);
        }
    }

    pub fn write(&mut self, offset: u64, _length: u64, value: u64) {
        let value = value as u32;
        match offset {
            ADDRESS if value & TEN_BIT as u32 != 0 => self.address = value & TEN_BIT_MASK,
            ADDRESS => self.address = value & 0x7f,
            COMMAND if self.command.is_none() && value >= 1 && value <= 3 => {
                self.command = Some(value);
                self.starting = true;
            }
            COUNT => {
                self.count = if value < FIFO_DEPTH as u32 {
                    value
                } else {
                    FIFO_DEPTH as u32
                }
            }
            DATA if self.transmit_count < FIFO_DEPTH => {
                self.transmit_fifo[self.transmit_count] = value as u8;
                self.transmit_count += 1;
            }
            ENABLE => self.enable = value & 1,
            SPEED => self.speed = if value < 2 { value } else { 2 },
            _ => {}
        }
    }
}
