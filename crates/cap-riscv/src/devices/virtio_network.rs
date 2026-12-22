// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::devices;
use crate::devices::byte_queue::ByteQueue;
use crate::devices::virtio_transport::VirtioTransport;
use crate::machine::memory::Memory;
use crate::protocol::message::Messages;
use crate::protocol::message::Stamp;
use crate::protocol::message::Value;
use crate::protocol::sizes::MESSAGE_LIMIT;
use crate::transport::Outbox;

const FEATURE_MAC: u64 = 1 << 5;
const FEATURE_VERSION_1: u64 = 1 << 32;
const HEADER_LENGTH: usize = 12;
const NETWORK_CARD: u32 = 1;
const NUMBER_OF_BUFFERS: usize = 10;
const RECEIVE: u16 = 0;
const TRANSMIT: u16 = 1;
const PIECE: usize = 4096;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct VirtioNetwork {
    incoming: ByteQueue,
    outgoing: ByteQueue,
    transport: VirtioTransport,
}

fn little(value: u64, width: usize, out: &mut [u8; 8]) {
    let mut index = 0;
    while index < width {
        out[index] = (value >> (8 * index)) as u8;
        index += 1;
    }
}

fn read_little(queue: &ByteQueue, offset: usize, width: usize) -> u64 {
    let mut bytes = [0u8; 8];
    queue.peek(offset, &mut bytes[..width]);
    let mut value = 0u64;
    let mut index = 0;
    while index < width {
        value |= (bytes[index] as u64) << (8 * index);
        index += 1;
    }
    value
}

impl VirtioNetwork {
    pub const KIND: &'static [u8] = b"ethernet";
    pub const SIZE: u64 = 0x1000;

    pub fn new(mac: [u8; 6]) -> VirtioNetwork {
        let configuration = [mac[0], mac[1], mac[2], mac[3], mac[4], mac[5], 0, 0];
        VirtioNetwork {
            incoming: ByteQueue::EMPTY,
            outgoing: ByteQueue::EMPTY,
            transport: VirtioTransport::new(
                NETWORK_CARD,
                FEATURE_VERSION_1 | FEATURE_MAC,
                2,
                &configuration,
            ),
        }
    }

    pub fn deadline(&self) -> Option<u64> {
        None
    }

    pub fn drain(&mut self, channel: &[u8], _cycle: u64, outbox: &mut Outbox) -> bool {
        while !self.outgoing.is_empty() {
            if outbox.room() == 0 {
                return false;
            }
            let cycle = read_little(&self.outgoing, 0, 8);
            let length = read_little(&self.outgoing, 8, 4) as usize;
            self.outgoing.skip(12);
            let slot = outbox.send(Stamp::Count(cycle), channel, b"frame");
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
        let slot = devices::hello(channel, base, VirtioNetwork::KIND, outbox);
        outbox.integer(slot, b"interrupt", interrupt as u64);
    }

    pub fn interrupt_pending(&self) -> bool {
        self.transport.interrupt_pending()
    }

    pub fn next_event(&self) -> Option<u64> {
        None
    }

    pub fn read(&mut self, offset: u64, length: u64) -> u64 {
        self.transport.read(offset, length)
    }

    pub fn receive(&mut self, messages: &Messages, slot: u16) {
        if !messages.kind(slot).is(b"frame") {
            return;
        }
        let length = match messages.find(slot, b"bytes") {
            Some(Value::Bytes { length, .. }) => length as u64,
            _ => 0,
        };
        let mut header = [0u8; 8];
        little(length, 4, &mut header);
        if !self.incoming.push(&header[..4]) {
            return;
        }
        if length > 0 {
            devices::bytes_into(messages, slot, b"bytes", &mut self.incoming);
        }
    }

    pub fn release(&mut self) {
        self.incoming.release();
        self.outgoing.release();
    }

    pub fn serve(&mut self, memory: &mut Memory, cycle: u64) {
        if self.transport.take_reset() {
            self.incoming.clear();
        }
        self.transport.take_notified(RECEIVE);
        let mut used = false;
        if self.transport.take_notified(TRANSMIT) {
            while let Some(chain) = match self.transport.queue(TRANSMIT) {
                Some(queue) => queue.take(memory),
                None => None,
            } {
                let total = chain.readable_length();
                let frame = total.saturating_sub(HEADER_LENGTH as u64);
                let mut header = [0u8; 8];
                little(cycle, 8, &mut header);
                self.outgoing.push(&header);
                little(frame, 4, &mut header);
                self.outgoing.push(&header[..4]);
                let mut piece = [0u8; PIECE];
                let mut done = 0u64;
                while done < frame {
                    let mut count = (frame - done) as usize;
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
                if let Some(queue) = self.transport.queue(TRANSMIT) {
                    queue.put(memory, chain.head, 0);
                }
                used = true;
            }
        }
        while !self.incoming.is_empty() {
            let chain = match self.transport.queue(RECEIVE) {
                Some(queue) => match queue.take(memory) {
                    Some(chain) => chain,
                    None => break,
                },
                None => break,
            };
            let length = read_little(&self.incoming, 0, 4) as usize;
            self.incoming.skip(4);
            let mut header = [0u8; HEADER_LENGTH];
            header[NUMBER_OF_BUFFERS] = 1;
            let mut written = chain.fill_at(memory, 0, &header);
            let mut piece = [0u8; PIECE];
            let mut done = 0;
            while done < length && done < MESSAGE_LIMIT {
                let mut count = length - done;
                if count > PIECE {
                    count = PIECE;
                }
                let got = self.incoming.take(&mut piece[..count]);
                if got == 0 {
                    break;
                }
                written += chain.fill_at(memory, (HEADER_LENGTH + done) as u64, &piece[..got]);
                done += got;
            }
            if done < length {
                self.incoming.skip(length - done);
            }
            if let Some(queue) = self.transport.queue(RECEIVE) {
                queue.put(memory, chain.head, written as u32);
            }
            used = true;
        }
        if used {
            self.transport.raise_used();
        }
    }

    pub fn tick(&mut self, _cycle: u64) {}

    pub fn write(&mut self, offset: u64, length: u64, value: u64) {
        self.transport.write(offset, length, value);
    }
}
