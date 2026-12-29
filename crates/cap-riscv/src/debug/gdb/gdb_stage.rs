// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod commands;

use crate::cli::ExitStatus;
use crate::cli::Status;
use crate::debug::capability::{CapKind, cap_reg_name, decode_from_message, message_cap_info};
use crate::devices::byte_queue::ByteQueue;
use crate::devices::stage::AnswerPurpose;
use crate::error::Error;
use crate::protocol::control::ControlRequest;
use crate::protocol::control::MAXIMUM_MEMORY_LENGTH;
use crate::protocol::message::InputItem;
use crate::protocol::message::Name;
use crate::protocol::message::Value;
use crate::runtime::Disposition;
use crate::runtime::Progress;
use crate::transport::CHUNK_BYTES;
use crate::transport::Io;
use crate::transport::Outbox;

use super::buffer::Buffer;
use super::debug_listener::DebugListener;
use super::remote_packet::RemotePacket;
use super::requests::Requests;
use super::{
    FIRST_CAP_REGISTER, FIRST_FLOAT_REGISTER, LISTEN, PACKET, PACKET_MOST, SIGNAL_INTERRUPT,
    SIGNAL_TRAP, hex_pair, integer_or, parse_hex, position, register_name, starts_with,
};

pub struct GdbStage {
    cap_kind: CapKind,
    incoming: ByteQueue,
    console: Name,
    embedded: bool,
    ended: Option<u64>,
    float_width: Option<usize>,
    harts: u64,
    interrupted: bool,
    listen: [u8; LISTEN],
    listen_length: usize,
    listener: Option<DebugListener>,
    requests: Requests,
    resumed: Option<u64>,
    selected: u64,
    waiting_for_stop: bool,
    width: usize,
}

impl GdbStage {
    pub fn advance(&mut self, outbox: &mut Outbox) -> Result<Progress, Error> {
        let before = self.requests.count();
        loop {
            let queued = self.requests.count();
            let waiting = self.incoming.len();
            self.requests.pump(outbox);
            self.packets();
            if self.requests.count() == queued && self.incoming.len() == waiting {
                break;
            }
        }
        if let Some(listener) = &mut self.listener {
            listener.flush(outbox);
        }
        if self.requests.count() > 0 {
            if self.requests.count() == before && outbox.room() == 0 {
                return Ok(Progress::Blocked);
            }
            return Ok(Progress::Running);
        }
        Ok(Progress::Waiting)
    }

    pub fn build(listen: &[u8], console: &[u8]) -> Result<GdbStage, Error> {
        if listen.len() > LISTEN {
            return Err(Error::refused(b"the `--gdb-listen` address is too long"));
        }
        let mut stage = GdbStage {
            cap_kind: CapKind::None,
            incoming: ByteQueue::EMPTY,
            console: Name::new(console),
            embedded: false,
            ended: None,
            float_width: None,
            harts: 1,
            interrupted: false,
            listen: [0; LISTEN],
            listen_length: listen.len(),
            listener: None,
            requests: Requests::new(),
            resumed: None,
            selected: 0,
            waiting_for_stop: false,
            width: 4,
        };
        stage.listen[..listen.len()].copy_from_slice(listen);
        Ok(stage)
    }

    pub fn finish(&mut self, outbox: &mut Outbox) -> Result<ExitStatus, Error> {
        if let Some(listener) = &mut self.listener {
            listener.flush(outbox);
        }
        Ok(ExitStatus::Success)
    }

    pub fn is_live(&self) -> bool {
        false
    }

    pub fn receive(&mut self, item: InputItem, outbox: &mut Outbox) -> Result<Disposition, Error> {
        match item {
            InputItem::Message(slot) => {
                self.receive_message(slot, outbox);
                self.requests.pump(outbox);
                Ok(Disposition::Pass)
            }
            InputItem::Mark => {
                if self.requests.free() == 0 {
                    return Ok(Disposition::Keep);
                }
                if self.ended.is_none() {
                    self.send(ControlRequest::Resume, AnswerPurpose::Ignore);
                }
                self.requests.pump(outbox);
                Ok(Disposition::Take)
            }
            InputItem::Transport { chunk, length } => {
                let mut bytes = [0u8; CHUNK_BYTES];
                let count = outbox.chunk(chunk, length, &mut bytes);
                if !self.incoming.push(&bytes[..count]) {
                    return Err(Error::internal(b"the GDB stage could not keep its input"));
                }
                self.packets();
                self.requests.pump(outbox);
                Ok(Disposition::Take)
            }
            InputItem::Ended => Ok(Disposition::Pass),
        }
    }

    pub fn release(&mut self) {
        self.incoming.release();
        if let Some(listener) = &mut self.listener {
            listener.release();
        }
        self.listener = None;
    }

    pub fn start(
        &mut self,
        io: &mut Io<'_>,
        _outbox: &mut Outbox,
        printer: &Status,
    ) -> Result<(), Error> {
        let listen = self.listen;
        let listener = DebugListener::open(
            &listen[..self.listen_length],
            b"GDB remote protocol",
            io,
            printer,
        )?;
        self.listener = Some(listener);
        Ok(())
    }

    fn answer(&mut self, slot: u16, outbox: &mut Outbox) {
        let request = match outbox.messages.integer_of(slot, b"request") {
            Some(request) => request,
            None => return,
        };
        let purpose = match self.requests.take_pending(request) {
            Some(purpose) => purpose,
            None => return,
        };
        if outbox.messages.kind(slot).is(b"refused") {
            if purpose != AnswerPurpose::Ignore {
                self.reply(b"E01");
            }
            return;
        }
        let width = self.width;
        let float_width = self.float_width;
        let pc_number = self.pc_number();
        let is_float = match purpose {
            AnswerPurpose::OneRegister(number) => self.is_float_register(number),
            _ => false,
        };
        let is_cap = match purpose {
            AnswerPurpose::OneRegister(number) => self.is_cap_register(number),
            _ => false,
        };
        let cap_kind = self.cap_kind;
        let embedded = self.embedded;
        let listener = match &mut self.listener {
            Some(listener) => listener,
            None => return,
        };
        let mut name = [0u8; 8];
        match purpose {
            AnswerPurpose::AllRegisters => {
                listener.begin_packet();
                let mut index = 0;
                while index < pc_number {
                    let length = register_name(b'x', index, &mut name);
                    let value = integer_or(outbox, slot, &name[..length], 0);
                    listener.packet_hex(&value.to_le_bytes()[..width]);
                    index += 1;
                }
                listener.packet_hex(&integer_or(outbox, slot, b"pc", 0).to_le_bytes()[..width]);
                if let Some(float_width) = float_width {
                    index = 0;
                    while index < 32 {
                        let length = register_name(b'f', index, &mut name);
                        let value = integer_or(outbox, slot, &name[..length], 0);
                        listener.packet_hex(&value.to_le_bytes()[..float_width]);
                        index += 1;
                    }
                    listener.packet_hex(&integer_or(outbox, slot, b"fcsr", 0).to_le_bytes()[..4]);
                }
                listener.end_packet();
            }
            AnswerPurpose::Capabilities => {
                let mut text = Buffer::new();
                let (msg_kind, msg_count) = message_cap_info(&outbox.messages, slot);
                if msg_kind != CapKind::None && msg_count > 0 {
                    let mut cname = [0u8; 12];
                    let mut summary = [0u8; 256];
                    let mut idx = 0;
                    while idx < msg_count {
                        if let Some(decoded) = decode_from_message(&outbox.messages, slot, idx) {
                            let clen = cap_reg_name(msg_kind, embedded, idx, &mut cname);
                            if clen > 0 {
                                let slen = decoded.format_summary(&mut summary);
                                text.add(&cname[..clen]);
                                text.byte(b' ');
                                text.add(&summary[..slen]);
                                text.byte(b'\n');
                            }
                        }
                        idx += 1;
                    }
                } else {
                    let mut value = [0u8; 512];
                    let mut index = 0;
                    while index < 34 {
                        let length = if index < 32 {
                            register_name(b'c', index, &mut name)
                        } else {
                            let given: &[u8] = if index == 32 { b"pcc" } else { b"ddc" };
                            name[..3].copy_from_slice(given);
                            3
                        };
                        if let Some(count) =
                            outbox.messages.text_of(slot, &name[..length], &mut value)
                        {
                            text.add(&name[..length]);
                            text.byte(b' ');
                            text.add(&value[..count]);
                            text.byte(b'\n');
                        }
                        index += 1;
                    }
                }
                if text.len() == 0 {
                    text.add(b"this machine has no capability registers\n");
                }
                listener.begin_packet();
                listener.packet_hex(text.bytes());
                listener.end_packet();
            }
            AnswerPurpose::CapabilityOne(cap_index) => {
                let mut text = Buffer::new();
                let (msg_kind, _) = message_cap_info(&outbox.messages, slot);
                let kind = if msg_kind != CapKind::None {
                    msg_kind
                } else {
                    cap_kind
                };
                if let Some(decoded) =
                    decode_from_message(&outbox.messages, slot, cap_index as usize)
                {
                    let mut cname = [0u8; 12];
                    let clen = cap_reg_name(kind, embedded, cap_index as usize, &mut cname);
                    let mut summary = [0u8; 256];
                    let slen = decoded.format_summary(&mut summary);
                    text.add(&cname[..clen]);
                    text.byte(b' ');
                    text.add(&summary[..slen]);
                    text.byte(b'\n');
                } else {
                    text.add(b"capability register unavailable\n");
                }
                listener.begin_packet();
                listener.packet_hex(text.bytes());
                listener.end_packet();
            }
            AnswerPurpose::CapabilityFor(_, _)
            | AnswerPurpose::Ignore
            | AnswerPurpose::MemoryFor(_)
            | AnswerPurpose::StackFor(_)
            | AnswerPurpose::Stepping
            | AnswerPurpose::VariablesFor(_) => {}
            AnswerPurpose::Memory => {
                let mut bytes = [0u8; MAXIMUM_MEMORY_LENGTH as usize];
                let count = match outbox.messages.bytes_of(slot, b"bytes", &mut bytes) {
                    Some(count) => count,
                    None => 0,
                };
                listener.begin_packet();
                listener.packet_hex(&bytes[..count]);
                listener.end_packet();
            }
            AnswerPurpose::Okay => listener.packet(b"OK"),
            AnswerPurpose::OneRegister(number) if is_cap => {
                let cap_idx = (number - u64::from(FIRST_CAP_REGISTER)) as usize;
                match decode_from_message(&outbox.messages, slot, cap_idx) {
                    Some(decoded) => {
                        let mut raw = [0u8; 17];
                        let rlen = decoded.encode_gdb_bytes(&mut raw);
                        listener.begin_packet();
                        listener.packet_hex(&raw[..rlen]);
                        listener.end_packet();
                    }
                    None => listener.packet(b"E01"),
                }
            }
            AnswerPurpose::OneRegister(number) if is_float => {
                let index = number - u64::from(FIRST_FLOAT_REGISTER);
                let length = register_name(b'f', index, &mut name);
                let value = integer_or(outbox, slot, &name[..length], 0);
                let shown = match float_width {
                    Some(float_width) => float_width,
                    None => width,
                };
                listener.begin_packet();
                listener.packet_hex(&value.to_le_bytes()[..shown]);
                listener.end_packet();
            }
            AnswerPurpose::OneRegister(number) => {
                let value = if number == pc_number {
                    integer_or(outbox, slot, b"pc", 0)
                } else {
                    let length = register_name(b'x', number, &mut name);
                    integer_or(outbox, slot, &name[..length], 0)
                };
                listener.begin_packet();
                listener.packet_hex(&value.to_le_bytes()[..width]);
                listener.end_packet();
            }
            AnswerPurpose::Value => {
                let value = integer_or(outbox, slot, b"value", 0);
                listener.begin_packet();
                listener.packet_hex(&value.to_le_bytes()[..width]);
                listener.end_packet();
            }
        }
    }

    fn exit_reply(&mut self, code: u64) {
        let pair = hex_pair(code as u8);
        if let Some(listener) = &mut self.listener {
            listener.begin_packet();
            listener.packet_bytes(b"W");
            if code > 0xff {
                listener.packet_number(code);
            } else {
                listener.packet_bytes(&pair);
            }
            listener.end_packet();
        }
    }

    fn hart_of(&self, thread: &[u8]) -> Option<u64> {
        let thread = parse_hex(thread)?;
        if thread >= 1 && thread <= self.harts {
            Some(thread - 1)
        } else {
            None
        }
    }

    fn hello(&mut self, slot: u16, outbox: &mut Outbox) {
        let harts = integer_or(outbox, slot, b"harts", 1);
        self.harts = if harts == 0 { 1 } else { harts };
        let mut isa = [0u8; 512];
        let length = match outbox.messages.text_of(slot, b"isa", &mut isa) {
            Some(length) => length,
            None => 0,
        };
        let isa = &isa[..length];
        self.cap_kind = CapKind::from_isa(isa);
        if starts_with(isa, b"rv64") {
            self.width = 8;
        }
        let letters = if isa.len() > 4 {
            &isa[4..]
        } else {
            b"" as &[u8]
        };
        let letters = match position(letters, b'_') {
            Some(end) => &letters[..end],
            None => letters,
        };
        self.embedded = starts_with(letters, b"e");
        self.float_width = if position(letters, b'd').is_some() || position(letters, b'g').is_some()
        {
            Some(8)
        } else if position(letters, b'f').is_some() {
            Some(4)
        } else {
            None
        };
    }

    fn is_cap_register(&self, register: u64) -> bool {
        let first = u64::from(FIRST_CAP_REGISTER);
        let total = self.cap_kind.total_count(self.embedded) as u64;
        total > 0 && register >= first && register < first + total
    }

    fn is_float_register(&self, register: u64) -> bool {
        let first = u64::from(FIRST_FLOAT_REGISTER);
        self.float_width.is_some() && register >= first && register < first + 32
    }

    fn packets(&mut self) {
        let mut data = [0u8; PACKET];
        while self.requests.free() >= PACKET_MOST && !self.requests.payload_queued {
            let packet = match RemotePacket::take(&mut self.incoming, &mut data) {
                Some(packet) => packet,
                None => return,
            };
            match packet {
                RemotePacket::Acknowledged | RemotePacket::Refused => {}
                RemotePacket::Damaged => {
                    if let Some(listener) = &mut self.listener {
                        listener.write(b"-");
                    }
                }
                RemotePacket::Interrupt => {
                    if self.waiting_for_stop {
                        self.interrupted = true;
                        self.send(ControlRequest::Halt, AnswerPurpose::Ignore);
                    }
                }
                RemotePacket::Packet(length) => {
                    if let Some(listener) = &mut self.listener {
                        listener.write(b"+");
                    }
                    self.parse_command(&data[..length]);
                }
            }
        }
    }

    fn pc_number(&self) -> u64 {
        if self.embedded { 16 } else { 32 }
    }

    fn receive_message(&mut self, slot: u16, outbox: &mut Outbox) {
        let stamp = outbox.messages.stamp(slot);
        if stamp.is_to_center() {
            return;
        }
        let channel = outbox.messages.channel(slot);
        let kind = outbox.messages.kind(slot);
        if channel.is(b"*") {
            if kind.is(b"begin") {
                crate::protocol::pipeline::stage(outbox, b"*", b"debug");
                self.send(ControlRequest::Halt, AnswerPurpose::Ignore);
            } else if kind.is(b"end") {
                let code = match outbox.messages.integer_of(slot, b"code") {
                    Some(code) => code,
                    None => 0,
                };
                self.ended = Some(code);
                if self.waiting_for_stop {
                    self.waiting_for_stop = false;
                    self.exit_reply(code);
                }
            } else if kind.is(b"hello") {
                self.hello(slot, outbox);
            }
        } else if channel.is(b"control") {
            let halted = kind.is(b"halted");
            if halted && self.waiting_for_stop {
                self.waiting_for_stop = false;
                let signal =
                    if self.interrupted && outbox.messages.text_is(slot, b"reason", b"request") {
                        SIGNAL_INTERRUPT
                    } else {
                        SIGNAL_TRAP
                    };
                self.interrupted = false;
                self.selected = integer_or(outbox, slot, b"hart", 0);
                self.resumed = None;
                self.stop_reply(signal);
            } else {
                if halted {
                    self.selected = integer_or(outbox, slot, b"hart", 0);
                }
                self.answer(slot, outbox);
            }
        } else if channel == self.console && kind.is(b"data") && self.waiting_for_stop {
            let (start, length) = match outbox.messages.find(slot, b"bytes") {
                Some(Value::Bytes { start, length }) => (start, length),
                _ => (0, 0),
            };
            if let Some(listener) = &mut self.listener {
                listener.begin_packet();
                listener.packet_bytes(b"O");
                let mut piece = [0u8; 4096];
                let mut offset = 0;
                loop {
                    let count = outbox
                        .messages
                        .payload(slot, start, length, offset, &mut piece);
                    if count == 0 {
                        break;
                    }
                    listener.packet_hex(&piece[..count]);
                    offset += count;
                }
                listener.end_packet();
            }
        }
    }

    fn reply(&mut self, text: &[u8]) {
        if let Some(listener) = &mut self.listener {
            listener.packet(text);
        }
    }

    fn send(&mut self, request: ControlRequest, purpose: AnswerPurpose) {
        let hart = match request {
            ControlRequest::Resume | ControlRequest::Step { .. } => match self.resumed {
                Some(hart) => hart,
                None => self.selected,
            },
            _ => self.selected,
        };
        self.requests.send(request, purpose, hart);
    }

    fn stop(&mut self) {
        self.requests.stop();
    }

    fn stop_reply(&mut self, signal: u8) {
        let thread = self.selected + 1;
        if let Some(listener) = &mut self.listener {
            listener.begin_packet();
            listener.packet_bytes(b"T");
            listener.packet_bytes(&hex_pair(signal));
            listener.packet_bytes(b"thread:");
            listener.packet_number(thread);
            listener.packet_bytes(b";");
            listener.end_packet();
        }
    }
}
