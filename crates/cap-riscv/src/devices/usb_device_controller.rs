// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::field::Field;
use cap_common::text::words;

use crate::devices::byte_queue::ByteQueue;
use crate::devices::usb_link_state::UsbLinkState;
use crate::machine::memory::Memory;
use crate::protocol::message::Messages;
use crate::protocol::message::Stamp;
use crate::protocol::message::Value;
use crate::transport::Outbox;

const ALERT_TEST: u64 = 0x0c;
const ALERT_WRITE_ENABLE: u32 = 0x8000_0000;
const AVAILABLE_OUT: u64 = 0x20;
const AVAILABLE_OUT_DEPTH: usize = 8;
const AVAILABLE_SETUP: u64 = 0x24;
const AVAILABLE_SETUP_DEPTH: usize = 4;
const BUFFER: u64 = 0x800;
const BUFFER_BYTES: usize = 64;
const BUFFER_COUNT: usize = 32;
const CONFIGURE_IN: u64 = 0x44;
const CONFIGURE_PENDING: u32 = 1 << 30;
const CONFIGURE_READY: u32 = 1 << 31;
const CONFIGURE_SENDING: u32 = 1 << 29;
const COUNTER_MASKS: [u32; 4] = [0x0fff_f000, 0x0fff_e000, 0x0fff_0000, 0x7800_0000];
const COUNTER_RESET: u32 = 1 << 31;
const COUNT_ERRORS: u64 = 0xa8;
const COUNT_IN: u64 = 0xa0;
const COUNT_IN_NO_DATA: u64 = 0xa4;
const COUNT_OUT: u64 = 0x9c;
const ENDPOINT_COUNT: u32 = 12;
const ENDPOINT_MASK: u32 = 0xfff;
const EVENT_DATA_TOGGLE_OUT: u32 = 1 << 12;
const EVENT_DROP_AVAILABLE_OUT: u32 = 1 << 14;
const EVENT_DROP_RECEIVED: u32 = 1 << 13;
const EVENT_IGNORE_AVAILABLE_SETUP: u32 = 1 << 15;
const EVENT_NO_DATA_IN: u32 = 1 << 13;
const FIFO_CONTROL: u64 = 0x98;
const INTERRUPT_AVAILABLE_OUT_EMPTY: u32 = 1 << 7;
const INTERRUPT_AVAILABLE_OVERFLOW: u32 = 1 << 9;
const INTERRUPT_AVAILABLE_SETUP_EMPTY: u32 = 1 << 17;
const INTERRUPT_DISCONNECTED: u32 = 1 << 2;
const INTERRUPT_ENABLE: u64 = 0x04;
const INTERRUPT_FRAME: u32 = 1 << 14;
const INTERRUPT_LINK_OUT_ERROR: u32 = 1 << 16;
const INTERRUPT_LINK_RESET: u32 = 1 << 4;
const INTERRUPT_LINK_RESUME: u32 = 1 << 6;
const INTERRUPT_LINK_SUSPEND: u32 = 1 << 5;
const INTERRUPT_MASK: u32 = 0x3_ffff;
const INTERRUPT_PACKET_RECEIVED: u32 = 1 << 0;
const INTERRUPT_PACKET_SENT: u32 = 1 << 1;
const INTERRUPT_POWERED: u32 = 1 << 15;
const INTERRUPT_RECEIVED_FULL: u32 = 1 << 8;
const INTERRUPT_STATE: u64 = 0x00;
const INTERRUPT_STATUS_KINDS: u32 = 0x2_0183;
const INTERRUPT_TEST: u64 = 0x08;
const IN_DATA_TOGGLE: u64 = 0x80;
const IN_ENABLE: u64 = 0x18;
const IN_ISOCHRONOUS: u64 = 0x78;
const IN_SENT: u64 = 0x38;
const IN_STALL: u64 = 0x40;
const MODEL: &[u8] = b"usb-device";
const OUT_DATA_TOGGLE: u64 = 0x7c;
const OUT_ENABLE: u64 = 0x14;
const OUT_ISOCHRONOUS: u64 = 0x74;
const OUT_STALL: u64 = 0x3c;
const PHY_CONFIG: u64 = 0x8c;
const PHY_CONFIG_MASK: u32 = 0xe7;
const PHY_CONFIG_RESET: u32 = 0x4;
const PHY_PINS_DRIVE: u64 = 0x88;
const PHY_PINS_DRIVE_MASK: u32 = 0x1_00ff;
const PHY_PINS_SENSE: u64 = 0x84;
const PHY_POWER_SENSE: u32 = 1 << 16;
const RECEIVED: u64 = 0x28;
const RECEIVED_DEPTH: usize = 8;
const RECEIVE_ENABLE_OUT: u64 = 0x30;
const RECEIVE_ENABLE_SETUP: u64 = 0x2c;
const SET_NAK_OUT: u64 = 0x34;
const STATUS: u64 = 0x1c;
const USB_CONTROL: u64 = 0x10;
const USB_CONTROL_ENABLE: u32 = 1;
const USB_CONTROL_RESUME_LINK_ACTIVE: u32 = 1 << 1;

const INCOMING_KINDS: [&[u8]; 8] = [
    b"in", b"out", b"reset", b"resume", b"setup", b"sof", b"suspend", b"vbus",
];
const KIND_IN: usize = 0;
const KIND_OUT: usize = 1;
const KIND_RESET: usize = 2;
const KIND_RESUME: usize = 3;
const KIND_SETUP: usize = 4;
const KIND_SOF: usize = 5;
const KIND_SUSPEND: usize = 6;
const KIND_VBUS: usize = 7;
const INCOMING_HEADER: usize = 30;

const OUTGOING_KINDS: [&[u8]; 6] = [b"timeout", b"stall", b"nak", b"ack", b"data", b"connect"];
const ANSWER_TIMEOUT: u8 = 0;
const ANSWER_STALL: u8 = 1;
const ANSWER_NAK: u8 = 2;
const ANSWER_ACK: u8 = 3;
const ANSWER_DATA: u8 = 4;
const ANSWER_CONNECT: u8 = 5;
const OUTGOING_HEADER: usize = 15;

#[derive(Clone, Copy, Eq, PartialEq)]
struct Fifo {
    items: [u32; 8],
    head: usize,
    length: usize,
}

impl Fifo {
    const EMPTY: Fifo = Fifo {
        items: [0; 8],
        head: 0,
        length: 0,
    };

    fn clear(&mut self) {
        self.head = 0;
        self.length = 0;
    }

    fn is_empty(&self) -> bool {
        self.length == 0
    }

    fn len(&self) -> usize {
        self.length
    }

    fn pop(&mut self) -> Option<u32> {
        if self.length == 0 {
            return None;
        }
        let value = self.items[self.head];
        self.head = (self.head + 1) % 8;
        self.length -= 1;
        Some(value)
    }

    fn push(&mut self, value: u32) {
        if self.length < 8 {
            self.items[(self.head + self.length) % 8] = value;
            self.length += 1;
        }
    }
}

#[derive(Clone, Copy)]
struct Incoming {
    kind: usize,
    endpoint: Option<u64>,
    address: u64,
    value: u64,
    length: usize,
    bytes: [u8; BUFFER_BYTES],
}

impl Incoming {
    fn stored(&self) -> usize {
        if self.length > BUFFER_BYTES {
            BUFFER_BYTES
        } else {
            self.length
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct UsbDeviceController {
    alert_test: u32,
    available_out: Fifo,
    available_setup: Fifo,
    buffer: [u8; BUFFER_BYTES * BUFFER_COUNT],
    configure_in: [u32; ENDPOINT_COUNT as usize],
    connect_changed: bool,
    counter_configurations: [u32; 4],
    counts: [u32; 4],
    device_address: u32,
    enable: bool,
    frame: u32,
    in_data_toggle: u32,
    in_enable: u32,
    in_isochronous: u32,
    in_sent: u32,
    in_stall: u32,
    incoming: ByteQueue,
    interrupt_enable: u32,
    interrupt_events: u32,
    interrupt_test: u32,
    link: UsbLinkState,
    out_data_toggle: u32,
    out_enable: u32,
    out_isochronous: u32,
    out_stall: u32,
    outgoing: ByteQueue,
    phy_config: u32,
    phy_pins_drive: u32,
    receive_enable_out: u32,
    receive_enable_setup: u32,
    received: Fifo,
    set_nak_out: u32,
    vbus: bool,
}

impl UsbDeviceController {
    pub const KIND: &'static [u8] = b"usb";
    pub const SIZE: u64 = 0x1000;

    pub fn new() -> UsbDeviceController {
        UsbDeviceController {
            alert_test: ALERT_WRITE_ENABLE,
            available_out: Fifo::EMPTY,
            available_setup: Fifo::EMPTY,
            buffer: [0; BUFFER_BYTES * BUFFER_COUNT],
            configure_in: [0; ENDPOINT_COUNT as usize],
            connect_changed: false,
            counter_configurations: [0; 4],
            counts: [0; 4],
            device_address: 0,
            enable: false,
            frame: 0,
            in_data_toggle: 0,
            in_enable: 0,
            in_isochronous: 0,
            in_sent: 0,
            in_stall: 0,
            incoming: ByteQueue::EMPTY,
            interrupt_enable: 0,
            interrupt_events: 0,
            interrupt_test: 0,
            link: UsbLinkState::Disconnected,
            out_data_toggle: 0,
            out_enable: 0,
            out_isochronous: 0,
            out_stall: 0,
            outgoing: ByteQueue::EMPTY,
            phy_config: PHY_CONFIG_RESET,
            phy_pins_drive: 0,
            receive_enable_out: 0,
            receive_enable_setup: 0,
            received: Fifo::EMPTY,
            set_nak_out: 0,
            vbus: false,
        }
    }

    fn act(&mut self, message: &Incoming, cycle: u64) {
        let kind = message.kind;
        if self.link == UsbLinkState::Resuming
            && (kind == KIND_IN
                || kind == KIND_OUT
                || kind == KIND_RESET
                || kind == KIND_SETUP
                || kind == KIND_SOF)
        {
            self.interrupt_events |= INTERRUPT_LINK_RESUME;
            self.link = UsbLinkState::ActiveNoFrame;
        }
        if kind == KIND_IN {
            self.transfer_in(message, cycle);
        } else if kind == KIND_OUT {
            self.transfer_out(message, cycle);
        } else if kind == KIND_RESET {
            self.reset_link();
        } else if kind == KIND_RESUME {
            match self.link {
                UsbLinkState::PoweredSuspended => {
                    self.interrupt_events |= INTERRUPT_LINK_RESUME;
                    self.link = UsbLinkState::Powered;
                }
                UsbLinkState::Suspended => self.link = UsbLinkState::Resuming,
                _ => {}
            }
        } else if kind == KIND_SETUP {
            self.transfer_setup(message, cycle);
        } else if kind == KIND_SOF {
            if self.link != UsbLinkState::Disconnected {
                self.frame = message.value as u32 & 0x7ff;
                self.interrupt_events |= INTERRUPT_FRAME;
                if self.link == UsbLinkState::ActiveNoFrame {
                    self.link = UsbLinkState::Active;
                }
            }
        } else if kind == KIND_SUSPEND {
            let next = match self.link {
                UsbLinkState::Powered => UsbLinkState::PoweredSuspended,
                UsbLinkState::Active | UsbLinkState::ActiveNoFrame => UsbLinkState::Suspended,
                other => other,
            };
            if next.is_suspended() && !self.link.is_suspended() {
                self.interrupt_events |= INTERRUPT_LINK_SUSPEND;
            }
            self.link = next;
        } else if kind == KIND_VBUS {
            let present = message.value != 0;
            if present && !self.vbus {
                self.interrupt_events |= INTERRUPT_POWERED;
            }
            self.vbus = present;
            self.settle_link();
        }
    }

    fn answer(&mut self, cycle: u64, kind: u8, endpoint: u32) {
        self.queue(cycle, kind, endpoint, 0, &[]);
    }

    fn queue(&mut self, cycle: u64, kind: u8, endpoint: u32, flag: u8, bytes: &[u8]) {
        let mut header = [0u8; OUTGOING_HEADER];
        Field::put64(&mut header, 0, cycle);
        header[8] = kind;
        Field::put32(&mut header, 9, endpoint);
        header[13] = flag;
        header[14] = bytes.len() as u8;
        if self.outgoing.push(&header) {
            self.outgoing.push(bytes);
        }
    }

    fn count(&mut self, counter: usize, events: u32, endpoint: u32) {
        let configuration = self.counter_configurations[counter];
        let enabled = counter == 2 || configuration & events != 0;
        if enabled && (configuration >> 16) & (1 << endpoint) != 0 && self.counts[counter] < 0xff {
            self.counts[counter] += 1;
        }
    }

    fn interrupt_state(&self) -> u32 {
        let mut status = 0;
        if !self.received.is_empty() {
            status |= INTERRUPT_PACKET_RECEIVED;
        }
        if self.in_sent != 0 {
            status |= INTERRUPT_PACKET_SENT;
        }
        if self.enable && self.available_out.is_empty() {
            status |= INTERRUPT_AVAILABLE_OUT_EMPTY;
        }
        if self.received.len() >= RECEIVED_DEPTH {
            status |= INTERRUPT_RECEIVED_FULL;
        }
        if self.enable && self.available_setup.is_empty() {
            status |= INTERRUPT_AVAILABLE_SETUP_EMPTY;
        }
        (self.interrupt_events & !INTERRUPT_STATUS_KINDS)
            | ((status | self.interrupt_test) & INTERRUPT_STATUS_KINDS)
    }

    fn is_addressed(&self, message: &Incoming) -> Option<u32> {
        let endpoint = {
            let endpoint = message.endpoint?;
            endpoint as u32
        };
        let address = message.address as u32;
        if self.link != UsbLinkState::Disconnected
            && address == self.device_address
            && endpoint < ENDPOINT_COUNT
        {
            Some(endpoint)
        } else {
            None
        }
    }

    fn reset_link(&mut self) {
        if self.link == UsbLinkState::Disconnected {
            return;
        }
        if self.link == UsbLinkState::Resuming || self.link == UsbLinkState::Suspended {
            self.interrupt_events |= INTERRUPT_LINK_RESUME;
        }
        self.link = UsbLinkState::ActiveNoFrame;
        self.interrupt_events |= INTERRUPT_LINK_RESET;
        self.device_address = 0;
        self.in_data_toggle = 0;
        self.out_data_toggle = 0;
        let mut i = 0;
        while i < ENDPOINT_COUNT as usize {
            if self.configure_in[i] & CONFIGURE_READY != 0 {
                self.configure_in[i] |= CONFIGURE_PENDING;
            }
            self.configure_in[i] &= !(CONFIGURE_READY | CONFIGURE_SENDING);
            i += 1;
        }
    }

    fn settle_link(&mut self) {
        if !self.vbus || !self.enable {
            if self.link != UsbLinkState::Disconnected {
                self.interrupt_events |= INTERRUPT_DISCONNECTED;
            }
            self.link = UsbLinkState::Disconnected;
        } else if self.link == UsbLinkState::Disconnected {
            self.link = UsbLinkState::Powered;
        }
    }

    fn store(&mut self, endpoint: u32, setup: bool, bytes: &[u8]) {
        let taken = if setup {
            self.available_setup.pop()
        } else {
            self.available_out.pop()
        };
        let buffer = match taken {
            Some(buffer) => buffer,
            None => 0,
        };
        let start = buffer as usize * BUFFER_BYTES;
        self.buffer[start..start + bytes.len()].copy_from_slice(bytes);
        let setup_bit: u32 = if setup { 1 } else { 0 };
        self.received
            .push((endpoint << 20) | (setup_bit << 19) | ((bytes.len() as u32) << 8) | buffer);
        self.out_data_toggle ^= 1 << endpoint;
        if self.set_nak_out & (1 << endpoint) != 0 {
            self.receive_enable_out &= !(1 << endpoint);
        }
    }

    fn endpoint_or_zero(message: &Incoming) -> u32 {
        match message.endpoint {
            Some(endpoint) => endpoint as u32,
            None => 0,
        }
    }

    fn transfer_in(&mut self, message: &Incoming, cycle: u64) {
        let endpoint = match self.is_addressed(message) {
            Some(endpoint) => endpoint,
            None => {
                self.answer(
                    cycle,
                    ANSWER_TIMEOUT,
                    UsbDeviceController::endpoint_or_zero(message),
                );
                return;
            }
        };
        let bit = 1 << endpoint;
        if self.in_enable & bit == 0 {
            self.answer(cycle, ANSWER_TIMEOUT, endpoint);
            return;
        }
        let configure = self.configure_in[endpoint as usize];
        let ready = configure & CONFIGURE_READY != 0;
        if !ready {
            self.count(1, EVENT_NO_DATA_IN, endpoint);
            self.count(2, 0, endpoint);
        }
        let isochronous = self.in_isochronous & bit != 0;
        if !isochronous && self.in_stall & bit != 0 {
            self.answer(cycle, ANSWER_STALL, endpoint);
            return;
        }
        if !isochronous && !ready {
            self.answer(cycle, ANSWER_NAK, endpoint);
            return;
        }
        let mut start = 0;
        let mut size = 0;
        if ready {
            start = (configure & 0x1f) as usize * BUFFER_BYTES;
            size = ((configure >> 8) & 0x7f) as usize;
            if size > BUFFER_BYTES {
                size = BUFFER_BYTES;
            }
        }
        let toggle = if isochronous {
            0
        } else {
            (self.in_data_toggle >> endpoint) & 1
        };
        let mut bytes = [0u8; BUFFER_BYTES];
        bytes[..size].copy_from_slice(&self.buffer[start..start + size]);
        self.queue(cycle, ANSWER_DATA, endpoint, toggle as u8, &bytes[..size]);
        if ready {
            self.configure_in[endpoint as usize] &= !(CONFIGURE_READY | CONFIGURE_SENDING);
            self.in_sent |= bit;
            if !isochronous {
                self.in_data_toggle ^= bit;
            }
        }
    }

    fn transfer_out(&mut self, message: &Incoming, cycle: u64) {
        let given = UsbDeviceController::endpoint_or_zero(message);
        let endpoint = match self.is_addressed(message) {
            Some(endpoint) if self.out_enable & (1 << endpoint) != 0 => endpoint,
            _ => {
                self.answer(cycle, ANSWER_TIMEOUT, given);
                return;
            }
        };
        let bit = 1 << endpoint;
        if message.length > BUFFER_BYTES {
            self.interrupt_events |= INTERRUPT_LINK_OUT_ERROR;
            self.answer(cycle, ANSWER_TIMEOUT, endpoint);
            return;
        }
        let bytes = message.bytes;
        let length = message.stored();
        let no_buffer = self.available_out.is_empty();
        let no_entry = self.received.len() >= RECEIVED_DEPTH - 1;
        let blocked = self.receive_enable_out & bit == 0 || no_buffer || no_entry;
        let mut drops = 0;
        if no_buffer {
            drops |= EVENT_DROP_AVAILABLE_OUT;
        }
        if no_entry {
            drops |= EVENT_DROP_RECEIVED;
        }
        let control = self.receive_enable_setup & bit != 0;
        if !control && self.out_isochronous & bit != 0 {
            if blocked {
                self.interrupt_events |= INTERRUPT_LINK_OUT_ERROR;
                self.count(0, drops, endpoint);
            } else {
                self.store(endpoint, false, &bytes[..length]);
            }
            self.answer(cycle, ANSWER_TIMEOUT, endpoint);
            return;
        }
        let toggle = message.value as u32 & 1;
        let stalled = self.out_stall & bit != 0;
        if toggle != (self.out_data_toggle >> endpoint) & 1 && !stalled {
            self.interrupt_events |= INTERRUPT_LINK_OUT_ERROR;
            self.count(0, EVENT_DATA_TOGGLE_OUT, endpoint);
            self.answer(cycle, ANSWER_ACK, endpoint);
        } else if stalled {
            self.interrupt_events |= INTERRUPT_LINK_OUT_ERROR;
            self.answer(cycle, ANSWER_STALL, endpoint);
        } else if blocked {
            self.interrupt_events |= INTERRUPT_LINK_OUT_ERROR;
            self.count(0, drops, endpoint);
            self.answer(cycle, ANSWER_NAK, endpoint);
        } else {
            self.store(endpoint, false, &bytes[..length]);
            self.answer(cycle, ANSWER_ACK, endpoint);
        }
    }

    fn transfer_setup(&mut self, message: &Incoming, cycle: u64) {
        let endpoint = match self.is_addressed(message) {
            Some(endpoint) => endpoint,
            None => {
                self.answer(
                    cycle,
                    ANSWER_TIMEOUT,
                    UsbDeviceController::endpoint_or_zero(message),
                );
                return;
            }
        };
        let bit = 1 << endpoint;
        if self.out_enable & bit != 0 {
            self.out_data_toggle &= !bit;
        }
        if self.in_enable & bit != 0 {
            self.in_data_toggle |= bit;
        }
        if self.out_enable & bit == 0 || self.receive_enable_setup & bit == 0 {
            self.answer(cycle, ANSWER_TIMEOUT, endpoint);
            return;
        }
        let no_buffer = self.available_setup.is_empty();
        let no_entry = self.received.len() >= RECEIVED_DEPTH;
        if message.length > BUFFER_BYTES || no_buffer || no_entry {
            let mut drops = 0;
            if no_buffer {
                drops |= EVENT_IGNORE_AVAILABLE_SETUP;
            }
            if no_entry {
                drops |= EVENT_DROP_RECEIVED;
            }
            self.count(0, drops, endpoint);
            self.interrupt_events |= INTERRUPT_LINK_OUT_ERROR;
            self.answer(cycle, ANSWER_TIMEOUT, endpoint);
            return;
        }
        let bytes = message.bytes;
        self.store(endpoint, true, &bytes[..message.stored()]);
        let index = endpoint as usize;
        if self.configure_in[index] & CONFIGURE_READY != 0 {
            self.configure_in[index] |= CONFIGURE_PENDING;
        }
        self.configure_in[index] &= !(CONFIGURE_READY | CONFIGURE_SENDING);
        self.in_stall &= !bit;
        self.out_stall &= !bit;
        self.answer(cycle, ANSWER_ACK, endpoint);
    }

    fn write_available(&mut self, setup: bool, value: u32) {
        if setup {
            if self.available_setup.len() >= AVAILABLE_SETUP_DEPTH {
                self.interrupt_events |= INTERRUPT_AVAILABLE_OVERFLOW;
            } else {
                self.available_setup.push(value & 0x1f);
            }
        } else if self.available_out.len() >= AVAILABLE_OUT_DEPTH {
            self.interrupt_events |= INTERRUPT_AVAILABLE_OVERFLOW;
        } else {
            self.available_out.push(value & 0x1f);
        }
    }

    fn write_control(&mut self, value: u32) {
        let enable = value & USB_CONTROL_ENABLE != 0;
        if enable != self.enable {
            self.connect_changed = true;
        }
        self.enable = enable;
        self.device_address = if enable { (value >> 16) & 0x7f } else { 0 };
        self.settle_link();
        if value & USB_CONTROL_RESUME_LINK_ACTIVE != 0 && self.link == UsbLinkState::Powered {
            self.link = UsbLinkState::Resuming;
        }
    }

    fn is_configure(offset: u64) -> bool {
        offset >= CONFIGURE_IN && offset < CONFIGURE_IN + 4 * ENDPOINT_COUNT as u64
    }

    pub fn deadline(&self) -> Option<u64> {
        None
    }

    pub fn drain(&mut self, channel: &[u8], _cycle: u64, outbox: &mut Outbox) -> bool {
        while !self.outgoing.is_empty() {
            if outbox.room() == 0 {
                return false;
            }
            let mut header = [0u8; OUTGOING_HEADER];
            self.outgoing.peek(0, &mut header);
            self.outgoing.skip(OUTGOING_HEADER);
            let length = header[14] as usize;
            let mut bytes = [0u8; BUFFER_BYTES];
            let got = self.outgoing.take(&mut bytes[..length]);
            let kind = header[8];
            let slot = outbox.send(
                Stamp::Count(Field::get64(&header, 0)),
                channel,
                OUTGOING_KINDS[kind as usize],
            );
            if kind == ANSWER_CONNECT {
                outbox.integer(slot, b"active", header[13] as u64);
            } else {
                outbox.integer(slot, b"endpoint", Field::get32(&header, 9) as u64);
                if kind == ANSWER_DATA {
                    outbox.integer(slot, b"toggle", header[13] as u64);
                    outbox.bytes(slot, b"bytes", &bytes[..got]);
                }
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
        let slot = outbox.send(Stamp::Count(0), channel, b"hello");
        outbox.integer(slot, b"at", base);
        outbox.integer(slot, b"interrupt", interrupt as u64);
        outbox.text(slot, b"model", MODEL);
    }

    pub fn interrupt_pending(&self) -> bool {
        self.interrupt_state() & self.interrupt_enable != 0
    }

    pub fn next_event(&self) -> Option<u64> {
        None
    }

    pub fn read(&mut self, offset: u64, length: u64) -> u64 {
        if offset >= BUFFER {
            let start = (offset - BUFFER) as usize;
            let mut end = start + length as usize;
            if end > self.buffer.len() {
                end = self.buffer.len();
            }
            if start >= end {
                return 0;
            }
            return Field::get(&self.buffer, start, end - start);
        }
        let value = match offset {
            ALERT_TEST => self.alert_test,
            COUNT_ERRORS | COUNT_IN | COUNT_IN_NO_DATA | COUNT_OUT => {
                let counter = ((offset - COUNT_OUT) / 4) as usize;
                (self.counter_configurations[counter] & COUNTER_MASKS[counter])
                    | self.counts[counter]
            }
            IN_DATA_TOGGLE => self.in_data_toggle,
            IN_ENABLE => self.in_enable,
            IN_ISOCHRONOUS => self.in_isochronous,
            IN_SENT => self.in_sent,
            IN_STALL => self.in_stall,
            INTERRUPT_ENABLE => self.interrupt_enable,
            INTERRUPT_STATE => self.interrupt_state(),
            OUT_DATA_TOGGLE => self.out_data_toggle,
            OUT_ENABLE => self.out_enable,
            OUT_ISOCHRONOUS => self.out_isochronous,
            OUT_STALL => self.out_stall,
            PHY_CONFIG => self.phy_config,
            PHY_PINS_DRIVE => self.phy_pins_drive,
            PHY_PINS_SENSE => {
                if self.vbus {
                    PHY_POWER_SENSE
                } else {
                    0
                }
            }
            RECEIVED => match self.received.pop() {
                Some(entry) => entry,
                None => 0,
            },
            RECEIVE_ENABLE_OUT => self.receive_enable_out,
            RECEIVE_ENABLE_SETUP => self.receive_enable_setup,
            SET_NAK_OUT => self.set_nak_out,
            STATUS => {
                let empty: u32 = if self.received.is_empty() { 1 } else { 0 };
                let setup_full: u32 = if self.available_setup.len() >= AVAILABLE_SETUP_DEPTH {
                    1
                } else {
                    0
                };
                let out_full: u32 = if self.available_out.len() >= AVAILABLE_OUT_DEPTH {
                    1
                } else {
                    0
                };
                let vbus: u32 = if self.vbus { 1 } else { 0 };
                (empty << 31)
                    | (setup_full << 30)
                    | ((self.received.len() as u32) << 24)
                    | (out_full << 23)
                    | ((self.available_setup.len() as u32) << 20)
                    | ((self.available_out.len() as u32) << 16)
                    | (vbus << 15)
                    | (self.link.value() << 12)
                    | self.frame
            }
            USB_CONTROL => {
                let enable: u32 = if self.enable { 1 } else { 0 };
                enable | (self.device_address << 16)
            }
            offset if UsbDeviceController::is_configure(offset) => {
                self.configure_in[((offset - CONFIGURE_IN) / 4) as usize]
            }
            _ => 0,
        };
        value as u64
    }

    pub fn receive(&mut self, messages: &Messages, slot: u16) {
        let name = messages.kind(slot);
        let kind = match words::index_of(name.as_bytes(), &INCOMING_KINDS) {
            Some(kind) => kind,
            None => return,
        };
        let mut header = [0u8; INCOMING_HEADER];
        header[0] = kind as u8;
        if let Some(endpoint) = messages.integer_of(slot, b"endpoint") {
            header[1] = 1;
            Field::put64(&mut header, 2, endpoint);
        }
        Field::put64(
            &mut header,
            10,
            value_or_zero(messages.integer_of(slot, b"address")),
        );
        let value_name: &[u8] = if kind == KIND_SOF {
            b"frame"
        } else if kind == KIND_VBUS {
            b"present"
        } else {
            b"toggle"
        };
        Field::put64(
            &mut header,
            18,
            value_or_zero(messages.integer_of(slot, value_name)),
        );
        let mut bytes = [0u8; BUFFER_BYTES];
        let mut length = 0usize;
        let mut stored = 0usize;
        if let Some(Value::Bytes {
            start,
            length: given,
        }) = messages.find(slot, b"bytes")
        {
            length = given as usize;
            stored = messages.payload(slot, start, given, 0, &mut bytes);
        }
        Field::put32(&mut header, 26, length as u32);
        if self.incoming.push(&header) {
            self.incoming.push(&bytes[..stored]);
        }
    }

    pub fn release(&mut self) {
        self.incoming.release();
        self.outgoing.release();
    }

    pub fn serve(&mut self, _memory: &mut Memory, _cycle: u64) {}

    pub fn tick(&mut self, cycle: u64) {
        if self.connect_changed {
            self.connect_changed = false;
            let active: u8 = if self.enable { 1 } else { 0 };
            self.queue(cycle, ANSWER_CONNECT, 0, active, &[]);
        }
        while !self.incoming.is_empty() {
            let mut header = [0u8; INCOMING_HEADER];
            self.incoming.peek(0, &mut header);
            self.incoming.skip(INCOMING_HEADER);
            let mut message = Incoming {
                kind: header[0] as usize,
                endpoint: if header[1] != 0 {
                    Some(Field::get64(&header, 2))
                } else {
                    None
                },
                address: Field::get64(&header, 10),
                value: Field::get64(&header, 18),
                length: Field::get32(&header, 26) as usize,
                bytes: [0; BUFFER_BYTES],
            };
            let stored = message.stored();
            self.incoming.take(&mut message.bytes[..stored]);
            self.act(&message, cycle);
        }
    }

    pub fn write(&mut self, offset: u64, length: u64, value: u64) {
        if offset >= BUFFER {
            if length >= 4 && offset.is_multiple_of(4) {
                let start = (offset - BUFFER) as usize;
                let mut end = start + length as usize;
                if end > self.buffer.len() {
                    end = self.buffer.len();
                }
                if start < end {
                    Field::set(&mut self.buffer, start, end - start, value);
                }
            }
            return;
        }
        let value = value as u32;
        match offset {
            ALERT_TEST => self.alert_test &= value | !ALERT_WRITE_ENABLE,
            AVAILABLE_OUT => self.write_available(false, value),
            AVAILABLE_SETUP => self.write_available(true, value),
            COUNT_ERRORS | COUNT_IN | COUNT_IN_NO_DATA | COUNT_OUT => {
                let counter = ((offset - COUNT_OUT) / 4) as usize;
                self.counter_configurations[counter] = value & COUNTER_MASKS[counter];
                if value & COUNTER_RESET != 0 {
                    self.counts[counter] = 0;
                }
            }
            FIFO_CONTROL => {
                if value & 1 != 0 {
                    self.available_out.clear();
                }
                if value & 2 != 0 {
                    self.available_setup.clear();
                }
                if value & 4 != 0 {
                    self.received.clear();
                }
            }
            IN_DATA_TOGGLE => {
                let mask = (value >> 16) & ENDPOINT_MASK;
                self.in_data_toggle = (self.in_data_toggle & !mask) | (value & mask);
            }
            IN_ENABLE => self.in_enable = value & ENDPOINT_MASK,
            IN_ISOCHRONOUS => self.in_isochronous = value & ENDPOINT_MASK,
            IN_SENT => self.in_sent &= !value,
            IN_STALL => self.in_stall = value & ENDPOINT_MASK,
            INTERRUPT_ENABLE => self.interrupt_enable = value & INTERRUPT_MASK,
            INTERRUPT_STATE => self.interrupt_events &= !(value & !INTERRUPT_STATUS_KINDS),
            INTERRUPT_TEST => {
                self.interrupt_events |= value & INTERRUPT_MASK & !INTERRUPT_STATUS_KINDS;
                self.interrupt_test = value & INTERRUPT_STATUS_KINDS;
            }
            OUT_DATA_TOGGLE => {
                let mask = (value >> 16) & ENDPOINT_MASK;
                self.out_data_toggle = (self.out_data_toggle & !mask) | (value & mask);
            }
            OUT_ENABLE => self.out_enable = value & ENDPOINT_MASK,
            OUT_ISOCHRONOUS => self.out_isochronous = value & ENDPOINT_MASK,
            OUT_STALL => self.out_stall = value & ENDPOINT_MASK,
            PHY_CONFIG => self.phy_config = value & PHY_CONFIG_MASK,
            PHY_PINS_DRIVE => self.phy_pins_drive = value & PHY_PINS_DRIVE_MASK,
            RECEIVE_ENABLE_OUT => {
                let update = !(value >> 16) & ENDPOINT_MASK;
                self.receive_enable_out = (self.receive_enable_out & !update) | (value & update);
            }
            RECEIVE_ENABLE_SETUP => self.receive_enable_setup = value & ENDPOINT_MASK,
            SET_NAK_OUT => self.set_nak_out = value & ENDPOINT_MASK,
            USB_CONTROL => self.write_control(value),
            offset if UsbDeviceController::is_configure(offset) => {
                let index = ((offset - CONFIGURE_IN) / 4) as usize;
                let cleared = value & (CONFIGURE_PENDING | CONFIGURE_SENDING);
                let kept =
                    self.configure_in[index] & (CONFIGURE_PENDING | CONFIGURE_SENDING) & !cleared;
                self.configure_in[index] = (value & (CONFIGURE_READY | 0x7f1f)) | kept;
            }
            _ => {}
        }
    }
}

fn value_or_zero(value: Option<u64>) -> u64 {
    match value {
        Some(value) => value,
        None => 0,
    }
}
