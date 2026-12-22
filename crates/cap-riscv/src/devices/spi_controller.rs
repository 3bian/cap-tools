// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::devices;
use crate::devices::byte_queue::ByteQueue;
use crate::machine::memory::Memory;
use crate::protocol::message::Messages;
use crate::protocol::message::Stamp;
use crate::protocol::message::Value;
use crate::transport::Outbox;

const CHIP_SELECTS: usize = 4;
const PIECE: usize = 4096;
const SEND_SELECT: u8 = 0;
const SEND_DATA: u8 = 1;

const BUSY: u32 = 1 << 0;
const CONTROL: u64 = 0x04;
const CONTROL_MASK: u32 = 0x31f;
const DATA: u64 = 0x00;
const DIVIDER: u64 = 0x0c;
const ENABLE: u64 = 0x10;
const FIFO_DEPTH: usize = 16;
const LEAST_SIGNIFICANT_FIRST: u32 = 1 << 4;
const MODE_SHIFT: u32 = 2;
const RECEIVE_NOT_EMPTY: u32 = 1 << 1;
const REPLIES_WANTED: u32 = 1 << 1;
const SELECT_ACTIVE: u32 = 1 << 0;
const STATUS: u64 = 0x08;
const TRANSMIT_FULL: u32 = 1 << 2;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct SpiController {
    answers: [ByteQueue; CHIP_SELECTS],
    burst: ByteQueue,
    byte_end: Option<u64>,
    chip_selects: u8,
    clock: u64,
    control: u32,
    deadline: Option<u64>,
    divider: u32,
    enable: u32,
    interrupt_raised: bool,
    outgoing: ByteQueue,
    receive_fifo: [u8; FIFO_DEPTH],
    receive_count: usize,
    select_changed: bool,
    transmit_fifo: [u8; FIFO_DEPTH],
    transmit_count: usize,
}

fn put_little(queue: &mut ByteQueue, value: u64, width: usize) {
    let mut bytes = [0u8; 8];
    let mut index = 0;
    while index < width {
        bytes[index] = (value >> (8 * index)) as u8;
        index += 1;
    }
    queue.push(&bytes[..width]);
}

fn take_little(queue: &mut ByteQueue, width: usize) -> u64 {
    let mut bytes = [0u8; 8];
    queue.take(&mut bytes[..width]);
    let mut value = 0u64;
    let mut index = 0;
    while index < width {
        value |= (bytes[index] as u64) << (8 * index);
        index += 1;
    }
    value
}

fn sub_channel(channel: &[u8], chip_select: u8) -> crate::error::Phrase {
    let mut full = crate::error::Phrase::of(&[channel, b"/"]);
    full.decimal(chip_select as u64);
    full
}

impl SpiController {
    pub const KIND: &'static [u8] = b"spi";
    pub const SIZE: u64 = 0x1000;

    pub fn add_chip_select(&mut self, chip_select: u8) {
        if (chip_select as usize) < CHIP_SELECTS {
            self.chip_selects |= 1 << chip_select;
        }
    }

    pub fn new(clock: u64) -> SpiController {
        SpiController {
            answers: [ByteQueue::EMPTY; CHIP_SELECTS],
            burst: ByteQueue::EMPTY,
            byte_end: None,
            chip_selects: 0,
            clock,
            control: 0,
            deadline: None,
            divider: 0,
            enable: 0,
            interrupt_raised: false,
            outgoing: ByteQueue::EMPTY,
            receive_fifo: [0; FIFO_DEPTH],
            receive_count: 0,
            select_changed: false,
            transmit_fifo: [0; FIFO_DEPTH],
            transmit_count: 0,
        }
    }

    fn chip_select(&self) -> u8 {
        ((self.control >> 8) & 3) as u8
    }

    fn complete(&mut self, answer: Option<u8>) {
        let length = self.burst.len();
        let mut answer_length = 0;
        if let Some(chip_select) = answer {
            answer_length = take_little(&mut self.answers[chip_select as usize], 4) as usize;
        }
        let mut index = 0;
        while index < length {
            let byte = match answer {
                Some(chip_select) if index < answer_length => {
                    match self.answers[chip_select as usize].pop() {
                        Some(byte) => byte,
                        None => 0xff,
                    }
                }
                _ => 0xff,
            };
            if self.receive_count < FIFO_DEPTH {
                self.receive_fifo[self.receive_count] = byte;
                self.receive_count += 1;
            }
            index += 1;
        }
        if let Some(chip_select) = answer
            && answer_length > length
        {
            self.answers[chip_select as usize].skip(answer_length - length);
        }
        self.finish_burst();
    }

    fn finish_burst(&mut self) {
        self.burst.clear();
        self.deadline = None;
        self.interrupt_raised = self.enable & 1 != 0;
    }

    fn status(&self) -> u32 {
        let mut status = 0;
        if self.byte_end.is_some() || self.deadline.is_some() || self.transmit_count > 0 {
            status |= BUSY;
        }
        if self.receive_count > 0 {
            status |= RECEIVE_NOT_EMPTY;
        }
        if self.transmit_count >= FIFO_DEPTH {
            status |= TRANSMIT_FULL;
        }
        status
    }

    pub fn deadline(&self) -> Option<u64> {
        self.deadline
    }

    pub fn drain(&mut self, channel: &[u8], _cycle: u64, outbox: &mut Outbox) -> bool {
        while !self.outgoing.is_empty() {
            if outbox.room() == 0 {
                return false;
            }
            let cycle = take_little(&mut self.outgoing, 8);
            let chip_select = take_little(&mut self.outgoing, 1) as u8;
            let send = take_little(&mut self.outgoing, 1) as u8;
            let full = sub_channel(channel, chip_select);
            if send == SEND_SELECT {
                let slot = outbox.send(Stamp::Count(cycle), full.bytes(), b"select");
                outbox.integer(slot, b"active", take_little(&mut self.outgoing, 8));
                outbox.integer(
                    slot,
                    b"least-significant-first",
                    take_little(&mut self.outgoing, 8),
                );
                outbox.integer(slot, b"mode", take_little(&mut self.outgoing, 8));
                outbox.integer(slot, b"speed", take_little(&mut self.outgoing, 8));
            } else {
                let reply = take_little(&mut self.outgoing, 1) == 1;
                let length = take_little(&mut self.outgoing, 4) as usize;
                let slot = outbox.send(Stamp::Count(cycle), full.bytes(), b"data");
                let offset = outbox.messages.reserve_bytes(slot, b"bytes", length);
                let mut piece = [0u8; PIECE];
                let mut done = 0;
                while done < length {
                    let mut count = length - done;
                    if count > PIECE {
                        count = PIECE;
                    }
                    let got = self.outgoing.take(&mut piece[..count]);
                    if got == 0 {
                        break;
                    }
                    outbox
                        .messages
                        .put_bytes(slot, offset + done, &piece[..got]);
                    done += got;
                }
                if reply {
                    outbox.boolean(slot, b"reply", true);
                }
            }
        }
        true
    }

    pub fn give_up(&mut self) {
        if self.deadline.is_some() {
            self.complete(None);
        }
    }

    pub fn hello_count(&self) -> usize {
        let count = self.chip_selects.count_ones() as usize;
        if count == 0 { 1 } else { count }
    }

    pub fn hello(
        &self,
        part: usize,
        channel: &[u8],
        base: u64,
        interrupt: u32,
        outbox: &mut Outbox,
    ) {
        if self.chip_selects == 0 {
            let slot = devices::hello(channel, base, SpiController::KIND, outbox);
            outbox.integer(slot, b"interrupt", interrupt as u64);
            return;
        }
        let mut seen = 0;
        let mut chip_select = 0u8;
        while (chip_select as usize) < CHIP_SELECTS {
            if self.chip_selects & (1 << chip_select) != 0 {
                if seen == part {
                    let full = sub_channel(channel, chip_select);
                    let slot = devices::hello(full.bytes(), base, SpiController::KIND, outbox);
                    outbox.integer(slot, b"chip-select", chip_select as u64);
                    outbox.integer(slot, b"interrupt", interrupt as u64);
                    return;
                }
                seen += 1;
            }
            chip_select += 1;
        }
    }

    pub fn interrupt_pending(&self) -> bool {
        self.interrupt_raised
    }

    pub fn next_event(&self) -> Option<u64> {
        match self.byte_end {
            Some(end) => Some(end),
            None => self.deadline,
        }
    }

    pub fn read(&mut self, offset: u64, _length: u64) -> u64 {
        let value = match offset {
            CONTROL => self.control,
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
            DIVIDER => self.divider,
            ENABLE => self.enable,
            STATUS => {
                self.interrupt_raised = false;
                self.status()
            }
            _ => 0,
        };
        value as u64
    }

    pub fn receive(&mut self, messages: &Messages, slot: u16) {
        if !messages.kind(slot).is(b"data") {
            return;
        }
        let channel = messages.channel(slot);
        let text = channel.as_bytes();
        let mut at = text.len();
        while at > 0 && text[at - 1] != b'/' {
            at -= 1;
        }
        if at == 0 {
            return;
        }
        let chip_select = match cap_common::text::number::parse_decimal(&text[at..], 255) {
            Some(chip_select) => chip_select as usize,
            None => return,
        };
        if chip_select >= CHIP_SELECTS {
            return;
        }
        let length = match messages.find(slot, b"bytes") {
            Some(Value::Bytes { length, .. }) => length as u64,
            _ => 0,
        };
        put_little(&mut self.answers[chip_select], length, 4);
        if length > 0 {
            devices::bytes_into(messages, slot, b"bytes", &mut self.answers[chip_select]);
        }
    }

    pub fn release(&mut self) {
        let mut index = 0;
        while index < CHIP_SELECTS {
            self.answers[index].release();
            index += 1;
        }
        self.burst.release();
        self.outgoing.release();
    }

    pub fn serve(&mut self, _memory: &mut Memory, _cycle: u64) {}

    pub fn tick(&mut self, cycle: u64) {
        let chip_select = self.chip_select();
        if self.select_changed {
            self.select_changed = false;
            put_little(&mut self.outgoing, cycle, 8);
            put_little(&mut self.outgoing, chip_select as u64, 1);
            put_little(&mut self.outgoing, SEND_SELECT as u64, 1);
            put_little(&mut self.outgoing, (self.control & SELECT_ACTIVE) as u64, 8);
            put_little(
                &mut self.outgoing,
                if self.control & LEAST_SIGNIFICANT_FIRST != 0 {
                    1
                } else {
                    0
                },
                8,
            );
            put_little(
                &mut self.outgoing,
                ((self.control >> MODE_SHIFT) & 3) as u64,
                8,
            );
            put_little(
                &mut self.outgoing,
                self.clock / (2 * (self.divider as u64 + 1)),
                8,
            );
        }
        if let Some(end) = self.byte_end
            && cycle >= end
        {
            self.byte_end = None;
            if self.transmit_count == 0 {
                let length = self.burst.len();
                put_little(&mut self.outgoing, end, 8);
                put_little(&mut self.outgoing, chip_select as u64, 1);
                put_little(&mut self.outgoing, SEND_DATA as u64, 1);
                let waits = self.control & REPLIES_WANTED != 0
                    && self.chip_selects & (1 << chip_select) != 0;
                put_little(&mut self.outgoing, if waits { 1 } else { 0 }, 1);
                put_little(&mut self.outgoing, length as u64, 4);
                let mut piece = [0u8; PIECE];
                let mut done = 0;
                while done < length {
                    let got = self.burst.peek(done, &mut piece);
                    if got == 0 {
                        break;
                    }
                    self.outgoing.push(&piece[..got]);
                    done += got;
                }
                if self.control & REPLIES_WANTED == 0 {
                    self.finish_burst();
                } else if self.chip_selects & (1 << chip_select) != 0 {
                    self.deadline = Some(end);
                } else {
                    self.complete(None);
                }
            }
        }
        if self.byte_end.is_none()
            && self.deadline.is_none()
            && self.control & SELECT_ACTIVE != 0
            && self.transmit_count > 0
        {
            let byte = self.transmit_fifo[0];
            let mut index = 1;
            while index < self.transmit_count {
                self.transmit_fifo[index - 1] = self.transmit_fifo[index];
                index += 1;
            }
            self.transmit_count -= 1;
            self.burst.push_byte(byte);
            self.byte_end = Some(cycle + 16 * (self.divider as u64 + 1));
        }
        if let Some(deadline) = self.deadline
            && cycle >= deadline
            && !self.answers[chip_select as usize].is_empty()
        {
            self.complete(Some(chip_select));
        }
    }

    pub fn write(&mut self, offset: u64, _length: u64, value: u64) {
        let value = value as u32;
        match offset {
            CONTROL => {
                if (value ^ self.control) & SELECT_ACTIVE != 0 {
                    self.select_changed = true;
                }
                self.control = value & CONTROL_MASK;
            }
            DATA if self.transmit_count < FIFO_DEPTH => {
                self.transmit_fifo[self.transmit_count] = value as u8;
                self.transmit_count += 1;
            }
            DIVIDER => self.divider = value,
            ENABLE => self.enable = value & 1,
            _ => {}
        }
    }
}
