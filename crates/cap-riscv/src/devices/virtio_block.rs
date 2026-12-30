// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::devices;
use crate::devices::byte_queue::ByteQueue;
use crate::devices::descriptor_chain::DescriptorChain;
use crate::devices::virtio_transport::VirtioTransport;
use crate::machine::memory::Memory;
use crate::protocol::message::Messages;
use crate::protocol::message::Stamp;
use crate::protocol::message::Value;
use crate::protocol::sizes;
use crate::transport::Outbox;

const ANSWER_DATA: u8 = 0;
const ANSWER_DONE: u8 = 1;
const ANSWER_ERROR: u8 = 2;
const BLOCK_DEVICE: u32 = 2;
const CONFIGURATION_LENGTH: usize = 0x40;
const FEATURE_FLUSH: u64 = 1 << 9;
const FEATURE_READ_ONLY: u64 = 1 << 5;
const FEATURE_SEG_MAX: u64 = 1 << 2;
const FEATURE_SIZE_MAX: u64 = 1 << 1;
const FEATURE_VERSION_1: u64 = 1 << 32;
const FLUSH: u32 = 4;
const GET_ID: u32 = 8;
const HEADER_LENGTH: usize = 16;
const IDENTITY: &[u8] = b"rve";
const IDENTITY_LENGTH: usize = 20;
const IN: u32 = 0;
const IO_ERROR: u8 = 1;
const MAX_SEGMENTS: u32 = 8;
const MAX_SEGMENT_SIZE: u32 = 4096;
const OK: u8 = 0;
const OUT: u32 = 1;
const PIECE: usize = 4096;
const SECTOR_SIZE: u64 = 512;
const SEND_FLUSH: u8 = 2;
const SEND_READ: u8 = 0;
const SEND_WRITE: u8 = 1;
const UNSUPPORTED: u8 = 2;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct VirtioBlock {
    answers: ByteQueue,
    capacity: u64,
    clock: u64,
    deadline: Option<u64>,
    latency: u64,
    outgoing: ByteQueue,
    pending: bool,
    rate: u64,
    read_only: bool,
    request: Option<(DescriptorChain, u32)>,
    transport: VirtioTransport,
}

impl VirtioBlock {
    pub const KIND: &'static [u8] = b"block";
    pub const SIZE: u64 = 0x1000;

    pub fn deadline(&self) -> Option<u64> {
        self.deadline
    }

    pub fn drain(&mut self, channel: &[u8], _cycle: u64, outbox: &mut Outbox) -> bool {
        while !self.outgoing.is_empty() {
            if outbox.room() == 0 {
                return false;
            }
            let cycle = take_little(&mut self.outgoing, 8);
            let send = take_little(&mut self.outgoing, 1) as u8;
            let sector = take_little(&mut self.outgoing, 8);
            let length = take_little(&mut self.outgoing, 8);
            if send == SEND_READ {
                let slot = outbox.send(Stamp::Count(cycle), channel, b"read");
                outbox.integer(slot, b"length", length);
                outbox.integer(slot, b"sector", sector);
            } else if send == SEND_WRITE {
                let slot = outbox.send(Stamp::Count(cycle), channel, b"write");
                let offset = outbox
                    .messages
                    .reserve_bytes(slot, b"bytes", length as usize);
                let mut piece = [0u8; PIECE];
                let mut done = 0;
                while done < length as usize {
                    let mut count = length as usize - done;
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
                outbox.integer(slot, b"sector", sector);
            } else {
                outbox.send(Stamp::Count(cycle), channel, b"flush");
            }
        }
        true
    }

    pub fn give_up(&mut self) {
        if self.request.is_some() {
            put_little(&mut self.answers, ANSWER_ERROR as u64, 1);
            put_little(&mut self.answers, 0, 4);
        }
    }

    pub fn hello(
        &self,
        _part: usize,
        channel: &[u8],
        base: u64,
        interrupt: u32,
        outbox: &mut Outbox,
    ) {
        let slot = devices::hello(channel, base, VirtioBlock::KIND, outbox);
        outbox.integer(slot, b"capacity", self.capacity);
        outbox.integer(slot, b"interrupt", interrupt as u64);
    }

    pub fn hello_count(&self) -> usize {
        1
    }

    pub fn interrupt_pending(&self) -> bool {
        self.transport.interrupt_pending()
    }

    pub fn new(clock: u64, capacity: u64, read_only: bool, latency: u64, rate: u64) -> VirtioBlock {
        let mut features =
            FEATURE_VERSION_1 | FEATURE_FLUSH | FEATURE_SIZE_MAX | FEATURE_SEG_MAX;
        if read_only {
            features |= FEATURE_READ_ONLY;
        }
        let mut configuration = [0u8; CONFIGURATION_LENGTH];
        let mut index = 0;
        while index < 8 {
            configuration[index] = (capacity >> (8 * index)) as u8;
            index += 1;
        }
        let mut i = 0;
        while i < 4 {
            configuration[8 + i] = (MAX_SEGMENT_SIZE >> (8 * i)) as u8;
            configuration[12 + i] = (MAX_SEGMENTS >> (8 * i)) as u8;
            i += 1;
        }
        VirtioBlock {
            answers: ByteQueue::EMPTY,
            capacity,
            clock,
            deadline: None,
            latency,
            outgoing: ByteQueue::EMPTY,
            pending: false,
            rate: if rate < 1 { 1 } else { rate },
            read_only,
            request: None,
            transport: VirtioTransport::new(BLOCK_DEVICE, features, 1, &configuration),
        }
    }

    pub fn next_event(&self) -> Option<u64> {
        self.deadline
    }

    pub fn read(&mut self, offset: u64, length: u64) -> u64 {
        self.transport.read(offset, length)
    }

    pub fn receive(&mut self, messages: &Messages, slot: u16) {
        let kind = messages.kind(slot);
        let answer = if kind.is(b"data") {
            ANSWER_DATA
        } else if kind.is(b"done") {
            ANSWER_DONE
        } else if kind.is(b"error") {
            ANSWER_ERROR
        } else {
            return;
        };
        let length = match messages.find(slot, b"bytes") {
            Some(Value::Bytes { length, .. }) => length as u64,
            _ => 0,
        };
        put_little(&mut self.answers, answer as u64, 1);
        put_little(&mut self.answers, length, 4);
        if length > 0 {
            devices::bytes_into(messages, slot, b"bytes", &mut self.answers);
        }
    }

    pub fn release(&mut self) {
        self.answers.release();
        self.outgoing.release();
    }

    pub fn serve(&mut self, memory: &mut Memory, cycle: u64) {
        if self.transport.take_reset() {
            self.answers.clear();
            self.deadline = None;
            self.pending = false;
            self.request = None;
        }
        if self.transport.take_notified(0) {
            self.pending = true;
        }
        loop {
            if self.request.is_some() {
                if let Some(deadline) = self.deadline
                    && cycle < deadline
                {
                    return;
                }
                if self.answers.is_empty() {
                    return;
                }
                self.complete(memory);
            }
            if !self.pending {
                return;
            }
            let chain = match self.transport.queue(0) {
                Some(queue) => match queue.take(memory) {
                    Some(chain) => chain,
                    None => {
                        self.pending = false;
                        return;
                    }
                },
                None => {
                    self.pending = false;
                    return;
                }
            };
            self.start(memory, chain, cycle);
        }
    }

    pub fn tick(&mut self, _cycle: u64) {}

    pub fn write(&mut self, offset: u64, length: u64, value: u64) {
        self.transport.write(offset, length, value);
    }

    fn complete(&mut self, memory: &mut Memory) {
        let (chain, kind) = match self.request {
            Some(request) => request,
            None => return,
        };
        self.request = None;
        self.deadline = None;
        let answer = take_little(&mut self.answers, 1) as u8;
        let length = take_little(&mut self.answers, 4) as usize;
        if answer == ANSWER_DATA && kind == IN {
            self.finish(memory, &chain, &[], length, OK);
            return;
        }
        self.answers.skip(length);
        if answer == ANSWER_DONE && (kind == OUT || kind == FLUSH) {
            self.finish(memory, &chain, &[], 0, OK);
        } else {
            self.finish(memory, &chain, &[], 0, IO_ERROR);
        }
    }

    fn duration(&self, bytes: u64) -> u64 {
        let clock = self.clock as u128;
        let waiting = (self.latency as u128 * clock).div_ceil(1_000_000_000);
        let moving = (bytes as u128 * clock).div_ceil(self.rate as u128);
        (waiting + moving) as u64
    }

    fn finish(
        &mut self,
        memory: &mut Memory,
        chain: &DescriptorChain,
        data: &[u8],
        queued: usize,
        status: u8,
    ) {
        let room = chain.writable_length();
        if room == 0 {
            self.answers.skip(queued);
            if let Some(queue) = self.transport.queue(0) {
                queue.put(memory, chain.head, 0);
            }
            self.transport.raise_used();
            return;
        }
        let total = (room - 1) as usize;
        let mut at = 0;
        let mut written = 0;
        let mut first = data.len();
        if first > total {
            first = total;
        }
        written += chain.fill_at(memory, 0, &data[..first]);
        at += first;
        let mut piece = [0u8; PIECE];
        let mut left = queued;
        while left > 0 {
            let mut count = left;
            if count > PIECE {
                count = PIECE;
            }
            let got = self.answers.take(&mut piece[..count]);
            if got == 0 {
                break;
            }
            left -= got;
            if at < total {
                let mut usable = got;
                if usable > total - at {
                    usable = total - at;
                }
                written += chain.fill_at(memory, at as u64, &piece[..usable]);
                at += usable;
            }
        }
        let zeros = [0u8; PIECE];
        while at < total {
            let mut count = total - at;
            if count > PIECE {
                count = PIECE;
            }
            written += chain.fill_at(memory, at as u64, &zeros[..count]);
            at += count;
        }
        written += chain.fill_at(memory, total as u64, &[status]);
        if let Some(queue) = self.transport.queue(0) {
            queue.put(memory, chain.head, written as u32);
        }
        self.transport.raise_used();
    }

    fn start(&mut self, memory: &mut Memory, chain: DescriptorChain, cycle: u64) {
        let readable = chain.readable_length();
        if readable < HEADER_LENGTH as u64 {
            self.finish(memory, &chain, &[], 0, IO_ERROR);
            return;
        }
        let mut header = [0u8; HEADER_LENGTH];
        chain.read(memory, 0, &mut header);
        let kind = header[0] as u32
            | (header[1] as u32) << 8
            | (header[2] as u32) << 16
            | (header[3] as u32) << 24;
        let mut sector = 0u64;
        let mut index = 0;
        while index < 8 {
            sector |= (header[8 + index] as u64) << (8 * index);
            index += 1;
        }
        let room = chain.writable_length().saturating_sub(1);
        let length = match kind {
            IN => room,
            OUT => readable - HEADER_LENGTH as u64,
            _ => 0,
        };
        let fits = length.is_multiple_of(SECTOR_SIZE)
            && length <= sizes::CHUNK_SIZE as u64
            && match sector.checked_mul(SECTOR_SIZE) {
                Some(start) => match start.checked_add(length) {
                    Some(end) => end <= self.capacity * SECTOR_SIZE,
                    None => false,
                },
                None => false,
            };
        let send = if kind == IN && fits {
            SEND_READ
        } else if kind == OUT && fits && !self.read_only {
            SEND_WRITE
        } else if kind == FLUSH {
            SEND_FLUSH
        } else if kind == GET_ID {
            let mut identity = [0u8; IDENTITY_LENGTH];
            let mut index = 0;
            while index < IDENTITY.len() {
                identity[index] = IDENTITY[index];
                index += 1;
            }
            self.finish(memory, &chain, &identity, 0, OK);
            return;
        } else if kind == IN || kind == OUT {
            self.finish(memory, &chain, &[], 0, IO_ERROR);
            return;
        } else {
            self.finish(memory, &chain, &[], 0, UNSUPPORTED);
            return;
        };
        put_little(&mut self.outgoing, cycle, 8);
        put_little(&mut self.outgoing, send as u64, 1);
        put_little(&mut self.outgoing, sector, 8);
        put_little(&mut self.outgoing, length, 8);
        if send == SEND_WRITE {
            let mut piece = [0u8; PIECE];
            let mut done = 0u64;
            while done < length {
                let mut count = (length - done) as usize;
                if count > PIECE {
                    count = PIECE;
                }
                let got = chain.read(memory, HEADER_LENGTH as u64 + done, &mut piece[..count]);
                if got == 0 {
                    break;
                }
                self.outgoing.push(&piece[..got]);
                done += got as u64;
            }
            while done < length {
                self.outgoing.push_byte(0);
                done += 1;
            }
        }
        self.deadline = Some(cycle + self.duration(length));
        self.request = Some((chain, kind));
    }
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
