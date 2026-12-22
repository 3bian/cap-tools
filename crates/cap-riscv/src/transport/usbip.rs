// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::region;
use cap_common::text::field::Field;

use crate::error::Error;
use crate::protocol::message::Stamp;
use crate::protocol::message::Value;
use crate::transport::CHUNK_BYTES;
use crate::transport::Outbox;
use crate::transport::Transport;

const BUS_IDENTIFIER: &[u8] = b"1-1";
const BUS_NUMBER: u64 = 1;
const CLEAR_FEATURE: u8 = 0x01;
const COMMAND_SUBMIT: u32 = 0x0001;
const COMMAND_UNLINK: u32 = 0x0002;
const CONFIGURATION_DESCRIPTOR: u8 = 0x02;
const CONFIGURATION_HEADER: usize = 9;
const CONNECTION_RESET: i32 = -104;
const DEVICE_DESCRIPTOR: u8 = 0x01;
const DEVICE_DESCRIPTOR_LENGTH: usize = 18;
const DEVICE_NUMBER: u64 = 1;
const DIRECTION_IN: u8 = 0x80;
const ENDPOINT_DESCRIPTOR: u8 = 0x05;
const FIRST_PACKET: usize = 8;
const FULL_SPEED: u64 = 2;
const GET_DESCRIPTOR: u8 = 0x06;
const HEADER_LENGTH: usize = 48;
const INTERFACE_DESCRIPTOR: u8 = 0x04;
const MAXIMUM_ERRORS: u8 = 3;
const MESSAGE_TOO_LONG: i32 = -90;
const NO_MEMORY: i32 = -12;
const OPERATION_HEADER: usize = 8;
const PATH: &[u8] = b"/cap-riscv/usb0";
const PROTOCOL_ERROR: i32 = -71;
const REPLY_DEVICE_LIST: u16 = 0x0005;
const REPLY_IMPORT: u16 = 0x0003;
const REPLY_SUBMIT: u32 = 0x0003;
const REPLY_UNLINK: u32 = 0x0004;
const REQUEST_DEVICE_LIST: u16 = 0x8005;
const REQUEST_IMPORT: u16 = 0x8003;
const RETRY_CYCLES: u64 = 1000;
const SET_ADDRESS: u8 = 0x05;
const SET_CONFIGURATION: u8 = 0x09;
const SET_INTERFACE: u8 = 0x0b;
const STALLED: i32 = -32;
const VERSION: u64 = 0x0111;

pub const TRANSFER_LIMIT: usize = 128 * 1024;
pub const TRANSFERS: usize = 16;
const OPERATIONS: usize = 8;
const DEVICE_LIMIT: usize = 64;
const CONFIGURATION_LIMIT: usize = 65536;
const INCOMING_LIMIT: usize = HEADER_LENGTH + TRANSFER_LIMIT + CHUNK_BYTES;
const OUTGOING_LIMIT: usize = HEADER_LENGTH + TRANSFER_LIMIT + 65536;
const DEVICE_FIELDS: usize = 256 + 32 + 12 + 6 + 3 + 2;

const INCOMING_AT: usize = 0;
const OUTGOING_AT: usize = INCOMING_AT + INCOMING_LIMIT;
const CONFIGURATION_AT: usize = OUTGOING_AT + OUTGOING_LIMIT;
const DATA_AT: usize = CONFIGURATION_AT + CONFIGURATION_LIMIT;
const REGION_SIZE: usize = DATA_AT + TRANSFERS * TRANSFER_LIMIT;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct UsbTransfer {
    pub cancelled: bool,
    pub endpoint: u8,
    pub errors: u8,
    pub filled: usize,
    pub inward: bool,
    pub length: usize,
    pub packets: u32,
    pub sent: usize,
    pub sequence: Option<u32>,
    pub setup: Option<[u8; 8]>,
    pub stage: UsbTransferStage,
    pub start_frame: u32,
    pub toggle: u8,
}

const IDLE: UsbTransfer = UsbTransfer {
    cancelled: false,
    endpoint: 0,
    errors: 0,
    filled: 0,
    inward: false,
    length: 0,
    packets: 0,
    sent: 0,
    sequence: None,
    setup: None,
    stage: UsbTransferStage::Data,
    start_frame: 0,
    toggle: 0,
};

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum UsbTransferStage {
    Data,
    Setup,
    Status,
}

pub struct UsbipServer {
    region: u32,
    incoming: usize,
    outgoing: usize,
    overflowed: bool,
    skip: usize,
    configuration: usize,
    device: [u8; DEVICE_LIMIT],
    device_length: usize,
    transfers: [UsbTransfer; TRANSFERS],
    used: [bool; TRANSFERS],
    order: [u8; TRANSFERS],
    queued: usize,
    current: Option<u8>,
    enumerated: bool,
    imported: bool,
    operation_codes: [u16; OPERATIONS],
    operation_bodies: [[u8; 32]; OPERATIONS],
    operation_count: usize,
    toggles: [u8; 16],
}

fn smaller(a: usize, b: usize) -> usize {
    if a < b { a } else { b }
}

fn little16(low: u8, high: u8) -> usize {
    (low as usize) | ((high as usize) << 8)
}

fn data_at(index: u8) -> usize {
    DATA_AT + index as usize * TRANSFER_LIMIT
}

impl UsbipServer {
    pub fn create() -> Result<UsbipServer, Error> {
        let region_handle = match region::create(REGION_SIZE) {
            Some(region_handle) => region_handle,
            None => {
                return Err(Error::internal(
                    b"no memory for the USB/IP server's buffers",
                ));
            }
        };
        Ok(UsbipServer {
            region: region_handle,
            incoming: 0,
            outgoing: 0,
            overflowed: false,
            skip: 0,
            configuration: 0,
            device: [0; DEVICE_LIMIT],
            device_length: 0,
            transfers: [IDLE; TRANSFERS],
            used: [false; TRANSFERS],
            order: [0; TRANSFERS],
            queued: 0,
            current: None,
            enumerated: false,
            imported: false,
            operation_codes: [0; OPERATIONS],
            operation_bodies: [[0; 32]; OPERATIONS],
            operation_count: 0,
            toggles: [0; 16],
        })
    }

    pub fn release(&mut self) {
        region::free(self.region);
    }

    pub fn answer(&mut self, outbox: &mut Outbox, slot: u16, channel: &[u8]) -> bool {
        let before = outbox.outgoing_count();
        self.answer_message(outbox, slot, channel);
        outbox.outgoing_count() > before
    }

    fn answer_message(&mut self, outbox: &mut Outbox, slot: u16, channel: &[u8]) {
        let cycle = match outbox.messages.stamp(slot) {
            Stamp::Count(cycle) => cycle,
            _ => 0,
        };
        let kind = outbox.messages.kind(slot);
        if kind.is(b"connect") {
            if outbox.messages.integer_of(slot, b"active") != Some(1) {
                return;
            }
            self.enumerated = false;
            if let Some(index) = self.current {
                self.used[index as usize] = false;
            }
            self.current = None;
            while self.queued > 0 {
                let index = self.pop_front();
                self.used[index as usize] = false;
            }
            let setup = [
                DIRECTION_IN,
                GET_DESCRIPTOR,
                0,
                DEVICE_DESCRIPTOR,
                0,
                0,
                FIRST_PACKET as u8,
                0,
            ];
            if let Some(index) = self.allocate() {
                self.transfers[index as usize] = UsbipServer::control(None, setup, 0);
                self.push_back(index);
            }
            let vbus = outbox.send(Stamp::Next, channel, b"vbus");
            outbox.integer(vbus, b"present", 1);
            outbox.send(Stamp::Next, channel, b"reset");
            self.start_next(cycle, outbox, channel);
            return;
        }
        let index = match self.current {
            Some(index) => index,
            None => return,
        };
        let mut transfer = self.transfers[index as usize];
        if transfer.cancelled {
            self.current = None;
            self.used[index as usize] = false;
            self.start_next(cycle, outbox, channel);
            return;
        }
        let maximum = self.maximum_packet(transfer.endpoint, transfer.inward);
        if kind.is(b"stall") {
            self.complete(index, STALLED, cycle, outbox, channel);
            return;
        }
        if kind.is(b"timeout") {
            self.transfers[index as usize].errors += 1;
            if self.transfers[index as usize].errors >= MAXIMUM_ERRORS {
                self.complete(index, PROTOCOL_ERROR, cycle, outbox, channel);
            } else {
                self.retry(index, cycle, outbox, channel);
            }
            return;
        }
        if kind.is(b"nak") {
            self.retry(index, cycle, outbox, channel);
            return;
        }
        let ack = kind.is(b"ack");
        let data = kind.is(b"data");
        if ack && transfer.stage == UsbTransferStage::Setup {
            transfer.stage = if transfer.length == 0 {
                UsbTransferStage::Status
            } else {
                UsbTransferStage::Data
            };
            transfer.toggle = 1;
        } else if ack && transfer.stage == UsbTransferStage::Data {
            let chunk = smaller(
                transfer.filled - smaller(transfer.sent, transfer.filled),
                maximum,
            );
            transfer.sent += chunk;
            transfer.toggle ^= 1;
            if transfer.setup.is_none() {
                self.toggles[(transfer.endpoint & 0x0f) as usize] = transfer.toggle;
            }
            if transfer.sent >= transfer.filled {
                if transfer.setup.is_none() {
                    self.transfers[index as usize] = transfer;
                    self.complete(index, 0, cycle, outbox, channel);
                    return;
                }
                transfer.stage = UsbTransferStage::Status;
                transfer.toggle = 1;
            }
        } else if (ack || data) && transfer.stage == UsbTransferStage::Status {
            self.complete(index, 0, cycle, outbox, channel);
            return;
        } else if data && transfer.stage == UsbTransferStage::Data {
            let received = self.append_data(index, &mut transfer, outbox, slot);
            if received < maximum || transfer.filled >= transfer.length {
                if transfer.filled > transfer.length {
                    transfer.filled = transfer.length;
                }
                if transfer.setup.is_none() {
                    self.transfers[index as usize] = transfer;
                    self.complete(index, 0, cycle, outbox, channel);
                    return;
                }
                transfer.stage = UsbTransferStage::Status;
                transfer.toggle = 1;
            }
        } else {
            return;
        }
        transfer.errors = 0;
        self.transfers[index as usize] = transfer;
        self.transaction(index, Stamp::Next, outbox, channel);
    }

    fn append_data(
        &mut self,
        index: u8,
        transfer: &mut UsbTransfer,
        outbox: &Outbox,
        slot: u16,
    ) -> usize {
        let (start, length) = match outbox.messages.find(slot, b"bytes") {
            Some(Value::Bytes { start, length }) => (start, length),
            _ => return 0,
        };
        let mut piece = [0u8; 1024];
        let mut offset = 0;
        while offset < length as usize {
            let count = outbox
                .messages
                .payload(slot, start, length, offset, &mut piece);
            if count == 0 {
                break;
            }
            let room = TRANSFER_LIMIT - transfer.filled;
            let kept = smaller(count, room);
            region::write(
                self.region,
                data_at(index) + transfer.filled,
                &piece[..kept],
            );
            transfer.filled += kept;
            offset += count;
        }
        length as usize
    }

    pub fn connection(&mut self) {
        self.incoming = 0;
        self.skip = 0;
        self.imported = false;
        self.operation_count = 0;
        let mut read = 0;
        let mut kept = 0;
        while read < self.queued {
            let index = self.order[read];
            if self.transfers[index as usize].sequence.is_none() {
                self.order[kept] = index;
                kept += 1;
            } else {
                self.used[index as usize] = false;
            }
            read += 1;
        }
        self.queued = kept;
        if let Some(index) = self.current
            && self.transfers[index as usize].sequence.is_some()
        {
            self.transfers[index as usize].cancelled = true;
        }
    }

    pub fn receive(&mut self, bytes: &[u8], outbox: &mut Outbox, channel: &[u8]) {
        let mut from = 0;
        if self.skip > 0 {
            from = smaller(self.skip, bytes.len());
            self.skip -= from;
        }
        let rest = &bytes[from..];
        if self.incoming + rest.len() > INCOMING_LIMIT {
            self.incoming = 0;
            return;
        }
        region::write(self.region, INCOMING_AT + self.incoming, rest);
        self.incoming += rest.len();
        self.parse();
        if self.current.is_none() {
            self.start_next(0, outbox, channel);
        }
    }

    pub fn take_outgoing(&mut self, transport: &Transport, outbox: &mut Outbox) {
        let mut piece = [0u8; 4096];
        let mut offset = 0;
        while offset < self.outgoing {
            let count = smaller(self.outgoing - offset, piece.len());
            region::read(self.region, OUTGOING_AT + offset, &mut piece[..count]);
            transport.write(outbox, &piece[..count]);
            offset += count;
        }
        self.outgoing = 0;
        if self.overflowed {
            outbox.overflowed = true;
            self.overflowed = false;
        }
    }

    fn emit(&mut self, bytes: &[u8]) {
        if self.outgoing + bytes.len() > OUTGOING_LIMIT {
            self.overflowed = true;
            return;
        }
        region::write(self.region, OUTGOING_AT + self.outgoing, bytes);
        self.outgoing += bytes.len();
    }

    fn emit_data(&mut self, index: u8, count: usize) {
        if self.outgoing + count > OUTGOING_LIMIT {
            self.overflowed = true;
            return;
        }
        region::copy_within(
            self.region,
            data_at(index),
            OUTGOING_AT + self.outgoing,
            count,
        );
        self.outgoing += count;
    }

    fn emit_operation(&mut self, code: u16, status: u32) {
        let mut header = [0u8; OPERATION_HEADER];
        Field::set_big(&mut header, 0, 2, VERSION);
        Field::set_big(&mut header, 2, 2, code as u64);
        Field::set_big(&mut header, 4, 4, status as u64);
        self.emit(&header);
    }

    fn answer_operations(&mut self) {
        if !self.enumerated {
            return;
        }
        let count = self.operation_count;
        self.operation_count = 0;
        let mut index = 0;
        while index < count {
            let code = self.operation_codes[index];
            if code == REQUEST_DEVICE_LIST {
                self.emit_operation(REPLY_DEVICE_LIST, 0);
                let mut one = [0u8; 4];
                Field::set_big(&mut one, 0, 4, 1);
                self.emit(&one);
                self.emit_device_fields();
                let interfaces = self.configuration_field(4);
                self.emit(&[interfaces]);
                self.emit_interfaces();
            } else if code == REQUEST_IMPORT {
                let body = self.operation_bodies[index];
                let mut end = 0;
                while end < body.len() && body[end] != 0 {
                    end += 1;
                }
                if &body[..end] != BUS_IDENTIFIER {
                    self.emit_operation(REPLY_IMPORT, 1);
                    index += 1;
                    continue;
                }
                self.emit_operation(REPLY_IMPORT, 0);
                self.emit_device_fields();
                let interfaces = self.configuration_field(4);
                self.emit(&[interfaces]);
                self.imported = true;
                return;
            } else {
                self.emit_operation(code & 0x7fff, 1);
            }
            index += 1;
        }
    }

    fn emit_header(&mut self, command: u32, sequence: u32, status: i32, rest: &[u32]) {
        let mut header = [0u8; HEADER_LENGTH];
        Field::set_big(&mut header, 0, 4, command as u64);
        Field::set_big(&mut header, 4, 4, sequence as u64);
        Field::set_big(&mut header, 20, 4, status as u32 as u64);
        let mut index = 0;
        while index < rest.len() {
            Field::set_big(&mut header, 24 + 4 * index, 4, rest[index] as u64);
            index += 1;
        }
        self.emit(&header);
    }

    fn complete(
        &mut self,
        index: u8,
        status: i32,
        cycle: u64,
        outbox: &mut Outbox,
        channel: &[u8],
    ) {
        self.finish_transfer(index, status);
        self.start_next(cycle, outbox, channel);
    }

    fn finish_transfer(&mut self, index: u8, status: i32) {
        let transfer = self.transfers[index as usize];
        if self.current == Some(index) {
            self.current = None;
        }
        self.used[index as usize] = false;
        if status == 0
            && let Some(setup) = transfer.setup
        {
            if setup[1] == SET_CONFIGURATION || setup[1] == SET_INTERFACE {
                self.toggles = [0; 16];
            } else if setup[1] == CLEAR_FEATURE && setup[0] & 0x1f == 2 {
                self.toggles[(setup[4] & 0x0f) as usize] = 0;
            }
        }
        match transfer.sequence {
            Some(sequence) => {
                let actual = if transfer.inward {
                    transfer.filled
                } else {
                    smaller(transfer.sent, transfer.filled)
                };
                self.emit_header(
                    REPLY_SUBMIT,
                    sequence,
                    status,
                    &[actual as u32, transfer.start_frame, transfer.packets],
                );
                if transfer.inward {
                    self.emit_data(index, transfer.filled);
                }
            }
            None => {
                self.enumerate_device(index, transfer, status);
                self.parse();
            }
        }
    }

    fn configuration_field(&self, offset: usize) -> u8 {
        if offset < self.configuration {
            region::byte(self.region, CONFIGURATION_AT + offset)
        } else {
            0
        }
    }

    fn device_byte(&self, offset: usize) -> u8 {
        if offset < self.device_length {
            self.device[offset]
        } else {
            0
        }
    }

    fn control(sequence: Option<u32>, setup: [u8; 8], filled: usize) -> UsbTransfer {
        let inward = setup[0] & DIRECTION_IN != 0;
        let mut transfer = IDLE;
        transfer.filled = if inward { 0 } else { filled };
        transfer.inward = inward;
        transfer.length = little16(setup[6], setup[7]);
        transfer.sequence = sequence;
        transfer.setup = Some(setup);
        transfer.stage = UsbTransferStage::Setup;
        transfer
    }

    fn emit_device_fields(&mut self) {
        let mut fields = [0u8; DEVICE_FIELDS];
        let mut at = 0;
        while at < PATH.len() {
            fields[at] = PATH[at];
            at += 1;
        }
        at = 0;
        while at < BUS_IDENTIFIER.len() {
            fields[256 + at] = BUS_IDENTIFIER[at];
            at += 1;
        }
        Field::set_big(&mut fields, 288, 4, BUS_NUMBER);
        Field::set_big(&mut fields, 292, 4, DEVICE_NUMBER);
        Field::set_big(&mut fields, 296, 4, FULL_SPEED);
        let mut word = 0;
        while word < 3 {
            let offset = 8 + 2 * word;
            fields[300 + 2 * word] = self.device_byte(offset + 1);
            fields[301 + 2 * word] = self.device_byte(offset);
            word += 1;
        }
        fields[306] = self.device_byte(4);
        fields[307] = self.device_byte(5);
        fields[308] = self.device_byte(6);
        fields[309] = self.configuration_field(5);
        fields[310] = self.device_byte(17);
        self.emit(&fields);
    }

    fn enumerate_device(&mut self, index: u8, transfer: UsbTransfer, status: i32) {
        let setup = match transfer.setup {
            Some(setup) => setup,
            None => return,
        };
        if status != 0 {
            return;
        }
        let kind = setup[3];
        let length = little16(setup[6], setup[7]);
        let mut next: Option<(u8, usize)> = None;
        if kind == DEVICE_DESCRIPTOR {
            self.device_length = smaller(transfer.filled, DEVICE_LIMIT);
            let count = self.device_length;
            region::read(self.region, data_at(index), &mut self.device[..count]);
            next = if length == FIRST_PACKET {
                Some((DEVICE_DESCRIPTOR, DEVICE_DESCRIPTOR_LENGTH))
            } else {
                Some((CONFIGURATION_DESCRIPTOR, CONFIGURATION_HEADER))
            };
        } else {
            let mut total = CONFIGURATION_HEADER;
            if transfer.filled >= 4 {
                let low = region::byte(self.region, data_at(index) + 2);
                let high = region::byte(self.region, data_at(index) + 3);
                total = little16(low, high);
            }
            self.configuration = smaller(transfer.filled, CONFIGURATION_LIMIT);
            region::copy_within(
                self.region,
                data_at(index),
                CONFIGURATION_AT,
                self.configuration,
            );
            if kind == CONFIGURATION_DESCRIPTOR
                && length == CONFIGURATION_HEADER
                && total > CONFIGURATION_HEADER
            {
                next = Some((CONFIGURATION_DESCRIPTOR, total));
            }
        }
        match next {
            Some((kind, length)) => {
                let setup = [
                    DIRECTION_IN,
                    GET_DESCRIPTOR,
                    0,
                    kind,
                    0,
                    0,
                    length as u8,
                    (length >> 8) as u8,
                ];
                if let Some(next_index) = self.allocate() {
                    self.transfers[next_index as usize] = UsbipServer::control(None, setup, 0);
                    self.push_front(next_index);
                }
            }
            None => {
                self.enumerated = true;
                self.answer_operations();
            }
        }
    }

    fn emit_interfaces(&mut self) {
        let mut offset = 0;
        while offset + 1 < self.configuration {
            let mut length = self.configuration_field(offset) as usize;
            if length < 2 {
                length = 2;
            }
            if self.configuration_field(offset + 1) == INTERFACE_DESCRIPTOR
                && offset + 3 < self.configuration
                && self.configuration_field(offset + 3) == 0
                && offset + 8 <= self.configuration
            {
                let triple = [
                    self.configuration_field(offset + 5),
                    self.configuration_field(offset + 6),
                    self.configuration_field(offset + 7),
                    0,
                ];
                self.emit(&triple);
            }
            offset += length;
        }
    }

    fn maximum_packet(&self, endpoint: u8, inward: bool) -> usize {
        if endpoint == 0 {
            let size = if self.device_length > 7 {
                self.device[7] as usize
            } else {
                FIRST_PACKET
            };
            return if size < 8 { 8 } else { size };
        }
        let wanted = endpoint | if inward { DIRECTION_IN } else { 0 };
        let mut offset = 0;
        while offset + 1 < self.configuration {
            let mut length = self.configuration_field(offset) as usize;
            if length < 2 {
                length = 2;
            }
            if self.configuration_field(offset + 1) == ENDPOINT_DESCRIPTOR
                && offset + 2 < self.configuration
                && self.configuration_field(offset + 2) == wanted
                && offset + 6 <= self.configuration
            {
                let size = little16(
                    self.configuration_field(offset + 4),
                    self.configuration_field(offset + 5),
                ) & 0x7ff;
                return if size < 1 { 1 } else { size };
            }
            offset += length;
        }
        64
    }

    fn drain(&mut self, count: usize) {
        let count = smaller(count, self.incoming);
        region::copy_within(
            self.region,
            INCOMING_AT + count,
            INCOMING_AT,
            self.incoming - count,
        );
        self.incoming -= count;
    }

    fn parse(&mut self) {
        loop {
            if !self.imported {
                if self.incoming < OPERATION_HEADER {
                    break;
                }
                let mut header = [0u8; OPERATION_HEADER];
                region::read(self.region, INCOMING_AT, &mut header);
                let code = Field::big(&header, 2, 2) as u16;
                let length = if code == REQUEST_IMPORT {
                    OPERATION_HEADER + 32
                } else {
                    OPERATION_HEADER
                };
                if self.incoming < length {
                    break;
                }
                let mut body = [0u8; 32];
                region::read(
                    self.region,
                    INCOMING_AT + OPERATION_HEADER,
                    &mut body[..length - OPERATION_HEADER],
                );
                self.drain(length);
                if self.operation_count < OPERATIONS {
                    self.operation_codes[self.operation_count] = code;
                    self.operation_bodies[self.operation_count] = body;
                    self.operation_count += 1;
                }
                self.answer_operations();
                continue;
            }
            if self.incoming < HEADER_LENGTH {
                break;
            }
            let mut header = [0u8; HEADER_LENGTH];
            region::read(self.region, INCOMING_AT, &mut header);
            let command = Field::big(&header, 0, 4) as u32;
            let sequence = Field::big(&header, 4, 4) as u32;
            let inward = Field::big(&header, 12, 4) == 1;
            let endpoint = Field::big(&header, 16, 4) as u8;
            if command == COMMAND_SUBMIT {
                let length = Field::big(&header, 0x18, 4) as usize;
                let start_frame = Field::big(&header, 0x1c, 4) as u32;
                let packets = Field::big(&header, 0x20, 4) as u32;
                if length > TRANSFER_LIMIT {
                    self.emit_header(
                        REPLY_SUBMIT,
                        sequence,
                        MESSAGE_TOO_LONG,
                        &[0, start_frame, packets],
                    );
                    self.drain(HEADER_LENGTH);
                    let payload = if inward { 0 } else { length };
                    let now = smaller(payload, self.incoming);
                    self.drain(now);
                    self.skip = payload - now;
                    continue;
                }
                let payload = if inward { 0 } else { length };
                if self.incoming < HEADER_LENGTH + payload {
                    break;
                }
                let index = match self.allocate() {
                    Some(index) => index,
                    None => {
                        self.emit_header(
                            REPLY_SUBMIT,
                            sequence,
                            NO_MEMORY,
                            &[0, start_frame, packets],
                        );
                        self.drain(HEADER_LENGTH + payload);
                        continue;
                    }
                };
                let mut setup = [0u8; 8];
                let mut at = 0;
                while at < 8 {
                    setup[at] = header[0x28 + at];
                    at += 1;
                }
                region::copy_within(
                    self.region,
                    INCOMING_AT + HEADER_LENGTH,
                    data_at(index),
                    payload,
                );
                self.drain(HEADER_LENGTH + payload);
                let mut transfer = if endpoint == 0 {
                    UsbipServer::control(Some(sequence), setup, payload)
                } else {
                    let mut transfer = IDLE;
                    transfer.endpoint = endpoint;
                    transfer.filled = payload;
                    transfer.inward = inward;
                    transfer.length = length;
                    transfer.sequence = Some(sequence);
                    transfer.stage = UsbTransferStage::Data;
                    transfer
                };
                transfer.packets = packets;
                transfer.start_frame = start_frame;
                self.transfers[index as usize] = transfer;
                self.push_back(index);
            } else if command == COMMAND_UNLINK {
                let target = Field::big(&header, 0x14, 4) as u32;
                self.drain(HEADER_LENGTH);
                let mut status = 0;
                let mut read = 0;
                let mut kept = 0;
                while read < self.queued {
                    let index = self.order[read];
                    if self.transfers[index as usize].sequence == Some(target) {
                        self.used[index as usize] = false;
                        status = CONNECTION_RESET;
                    } else {
                        self.order[kept] = index;
                        kept += 1;
                    }
                    read += 1;
                }
                self.queued = kept;
                if let Some(index) = self.current
                    && self.transfers[index as usize].sequence == Some(target)
                {
                    self.transfers[index as usize].cancelled = true;
                    status = CONNECTION_RESET;
                }
                self.emit_header(REPLY_UNLINK, sequence, status, &[]);
            } else {
                self.incoming = 0;
                break;
            }
        }
    }

    fn retry(&mut self, index: u8, cycle: u64, outbox: &mut Outbox, channel: &[u8]) {
        self.transaction(index, Stamp::At(cycle + RETRY_CYCLES), outbox, channel);
    }

    fn start_next(&mut self, cycle: u64, outbox: &mut Outbox, channel: &[u8]) {
        let _ = cycle;
        while self.queued > 0 {
            let index = self.pop_front();
            let transfer = self.transfers[index as usize];
            if transfer.sequence.is_some() && !self.imported {
                self.used[index as usize] = false;
                continue;
            }
            if let Some(setup) = transfer.setup
                && setup[0] & 0x60 == 0
                && setup[1] == SET_ADDRESS
            {
                self.finish_transfer(index, 0);
                continue;
            }
            if transfer.setup.is_none() {
                self.transfers[index as usize].toggle =
                    self.toggles[(transfer.endpoint & 0x0f) as usize];
            }
            self.current = Some(index);
            self.transaction(index, Stamp::Next, outbox, channel);
            return;
        }
    }

    fn transaction(&self, index: u8, stamp: Stamp, outbox: &mut Outbox, channel: &[u8]) {
        let transfer = self.transfers[index as usize];
        let status_inward = !transfer.inward || transfer.length == 0;
        let (kind, toggle): (&[u8], Option<u64>) = match transfer.stage {
            UsbTransferStage::Setup => (b"setup", None),
            UsbTransferStage::Data if transfer.inward => (b"in", None),
            UsbTransferStage::Data => (b"out", Some(transfer.toggle as u64)),
            UsbTransferStage::Status if status_inward => (b"in", None),
            UsbTransferStage::Status => (b"out", Some(1)),
        };
        let slot = outbox.send(stamp, channel, kind);
        outbox.integer(slot, b"address", 0);
        outbox.integer(slot, b"endpoint", transfer.endpoint as u64);
        if let Some(toggle) = toggle {
            outbox.integer(slot, b"toggle", toggle);
        }
        match transfer.stage {
            UsbTransferStage::Setup => {
                let setup = match transfer.setup {
                    Some(setup) => setup,
                    None => [0; 8],
                };
                outbox.bytes(slot, b"bytes", &setup);
            }
            UsbTransferStage::Data if !transfer.inward => {
                let maximum = self.maximum_packet(transfer.endpoint, false);
                let sent = smaller(transfer.sent, transfer.filled);
                let end = smaller(sent + maximum, transfer.filled);
                let mut packet = [0u8; 2048];
                let count = smaller(end - sent, packet.len());
                region::read(self.region, data_at(index) + sent, &mut packet[..count]);
                outbox.bytes(slot, b"bytes", &packet[..count]);
            }
            UsbTransferStage::Status if !status_inward => {
                outbox.bytes(slot, b"bytes", &[]);
            }
            _ => {}
        }
    }

    fn allocate(&mut self) -> Option<u8> {
        let mut index = 0;
        while index < TRANSFERS {
            if !self.used[index] {
                self.used[index] = true;
                self.transfers[index] = IDLE;
                return Some(index as u8);
            }
            index += 1;
        }
        None
    }

    fn push_back(&mut self, index: u8) {
        if self.queued < TRANSFERS {
            self.order[self.queued] = index;
            self.queued += 1;
        }
    }

    fn push_front(&mut self, index: u8) {
        if self.queued >= TRANSFERS {
            return;
        }
        let mut at = self.queued;
        while at > 0 {
            self.order[at] = self.order[at - 1];
            at -= 1;
        }
        self.order[0] = index;
        self.queued += 1;
    }

    fn pop_front(&mut self) -> u8 {
        let index = self.order[0];
        let mut at = 1;
        while at < self.queued {
            self.order[at - 1] = self.order[at];
            at += 1;
        }
        self.queued -= 1;
        index
    }
}
