// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::file::File;
use cap_common::system::socket::Socket;
use cap_common::text::number;

use crate::cli::ExitStatus;
use crate::cli::Status;
use crate::debug::capability::{
    CapKind, cap_reg_name, decode_from_message, message_cap_info, parse_cap_reg_name,
};
use crate::devices::byte_queue::ByteQueue;
use crate::devices::stage::AnswerPurpose;
use crate::error::Error;
use crate::error::Number;
use crate::error::Phrase;
use crate::error::codes;
use crate::protocol::control::ControlRequest;
use crate::protocol::control::MAXIMUM_MEMORY_LENGTH;
use crate::protocol::message::InputItem;
use crate::protocol::message::Name;
use crate::protocol::message::Stamp;
use crate::protocol::message::Value;
use crate::runtime::Disposition;
use crate::runtime::Progress;
use crate::transport::CHUNK_BYTES;
use crate::transport::Io;
use crate::transport::Marks;
use crate::transport::Outbox;

const ESCAPE: u8 = 0x7d;
pub const FIRST_FLOAT_REGISTER: u32 = 33;
pub const FLOAT_CONTROL_REGISTER: u32 = 68;
pub const FIRST_CAP_REGISTER: u32 = 4161;
const FLOAT_REGISTER_NAMES: [&[u8]; 32] = [
    b"ft0", b"ft1", b"ft2", b"ft3", b"ft4", b"ft5", b"ft6", b"ft7", b"fs0", b"fs1", b"fa0", b"fa1",
    b"fa2", b"fa3", b"fa4", b"fa5", b"fa6", b"fa7", b"fs2", b"fs3", b"fs4", b"fs5", b"fs6", b"fs7",
    b"fs8", b"fs9", b"fs10", b"fs11", b"ft8", b"ft9", b"ft10", b"ft11",
];
const INTERRUPT: u8 = 0x03;
const REGISTER_NAMES: [&[u8]; 32] = [
    b"zero", b"ra", b"sp", b"gp", b"tp", b"t0", b"t1", b"t2", b"fp", b"s1", b"a0", b"a1", b"a2",
    b"a3", b"a4", b"a5", b"a6", b"a7", b"s2", b"s3", b"s4", b"s5", b"s6", b"s7", b"s8", b"s9",
    b"s10", b"s11", b"t3", b"t4", b"t5", b"t6",
];
pub const PACKET: usize = 32 * 1024;
const DESCRIPTION: usize = 16384;
const QUEUE: usize = 160;
const PACKET_MOST: usize = 66;
const PENDING: usize = QUEUE;
const LISTEN: usize = 256;
const FIRST_CSR: u64 = 65;
const SIGNAL_INTERRUPT: u8 = 2;
const SIGNAL_TRAP: u8 = 5;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum RemotePacket {
    Acknowledged,
    Damaged,
    Interrupt,
    Packet(usize),
    Refused,
}

impl RemotePacket {
    pub fn checksum(data: &[u8]) -> u8 {
        let mut sum = 0u8;
        let mut index = 0;
        while index < data.len() {
            sum = sum.wrapping_add(data[index]);
            index += 1;
        }
        sum
    }

    pub fn take(buffer: &mut ByteQueue, data: &mut [u8]) -> Option<RemotePacket> {
        loop {
            let mut first = [0u8; 1];
            if buffer.peek(0, &mut first) == 0 {
                return None;
            }
            match first[0] {
                b'+' => {
                    buffer.skip(1);
                    return Some(RemotePacket::Acknowledged);
                }
                b'-' => {
                    buffer.skip(1);
                    return Some(RemotePacket::Refused);
                }
                INTERRUPT => {
                    buffer.skip(1);
                    return Some(RemotePacket::Interrupt);
                }
                b'$' => return RemotePacket::take_packet(buffer, data),
                _ => buffer.skip(1),
            }
        }
    }

    fn take_packet(buffer: &mut ByteQueue, data: &mut [u8]) -> Option<RemotePacket> {
        let mut scan = [0u8; PACKET + 3];
        let count = buffer.peek(0, &mut scan);
        let mut end = 1;
        while end < count && scan[end] != b'#' {
            end += 1;
        }
        if end == count {
            if count == scan.len() {
                buffer.skip(count);
                return Some(RemotePacket::Damaged);
            }
            return None;
        }
        if count < end + 3 {
            return None;
        }
        let given = match (hex_digit(scan[end + 1]), hex_digit(scan[end + 2])) {
            (Some(high), Some(low)) => Some((high << 4) | low),
            _ => None,
        };
        buffer.skip(end + 3);
        let escaped = &scan[1..end];
        if given != Some(RemotePacket::checksum(escaped)) {
            return Some(RemotePacket::Damaged);
        }
        let mut length = 0;
        let mut index = 0;
        while index < escaped.len() && length < data.len() {
            if escaped[index] == ESCAPE {
                index += 1;
                let next = if index < escaped.len() {
                    escaped[index]
                } else {
                    0
                };
                data[length] = next ^ 0x20;
            } else {
                data[length] = escaped[index];
            }
            length += 1;
            index += 1;
        }
        Some(RemotePacket::Packet(length))
    }

    pub fn target_description(
        bits: u32,
        float_bits: Option<u32>,
        embedded: bool,
        out: &mut Buffer,
    ) {
        RemotePacket::target_description_with_caps(bits, float_bits, embedded, CapKind::None, out);
    }

    pub fn target_description_with_caps(
        bits: u32,
        float_bits: Option<u32>,
        embedded: bool,
        cap_kind: CapKind,
        out: &mut Buffer,
    ) {
        out.add(b"<?xml version=\"1.0\"?>\n<!DOCTYPE target SYSTEM \"gdb-target.dtd\">\n<target>\n  <architecture>riscv:rv");
        out.decimal(u64::from(bits));
        out.add(b"</architecture>\n  <feature name=\"org.gnu.gdb.riscv.cpu\">\n");
        let count = if embedded { 16 } else { REGISTER_NAMES.len() };
        let mut number = 0;
        while number < count {
            let name = REGISTER_NAMES[number];
            let kind: &[u8] = if name == b"ra" {
                b"code_ptr"
            } else if name == b"sp" || name == b"gp" || name == b"tp" || name == b"fp" {
                b"data_ptr"
            } else {
                b"int"
            };
            RemotePacket::register_line(out, name, u64::from(bits), kind, number as u64);
            number += 1;
        }
        RemotePacket::register_line(out, b"pc", u64::from(bits), b"code_ptr", count as u64);
        out.add(b"  </feature>\n");
        if let Some(float_bits) = float_bits {
            out.add(b"  <feature name=\"org.gnu.gdb.riscv.fpu\">\n");
            let kind: &[u8] = if float_bits == 64 {
                out.add(b"    <union id=\"riscv_double\">\n      <field name=\"float\" type=\"ieee_single\"/>\n      <field name=\"double\" type=\"ieee_double\"/>\n    </union>\n");
                b"riscv_double"
            } else {
                b"ieee_single"
            };
            let mut number = 0;
            while number < FLOAT_REGISTER_NAMES.len() {
                let register = u64::from(FIRST_FLOAT_REGISTER) + number as u64;
                RemotePacket::register_line(
                    out,
                    FLOAT_REGISTER_NAMES[number],
                    u64::from(float_bits),
                    kind,
                    register,
                );
                number += 1;
            }
            RemotePacket::register_line(
                out,
                b"fcsr",
                32,
                b"int",
                u64::from(FLOAT_CONTROL_REGISTER),
            );
            out.add(b"  </feature>\n");
        }
        if cap_kind != CapKind::None {
            let cap_bits: u64 = if cap_kind == CapKind::Rv64y { 136 } else { 72 };
            let cap_count = cap_kind.total_count(embedded);
            out.add(b"  <feature name=\"org.gnu.gdb.riscv.cheri\">\n");
            let mut cname = [0u8; 12];
            let mut idx = 0;
            while idx < cap_count {
                let clen = cap_reg_name(cap_kind, embedded, idx, &mut cname);
                if clen > 0 {
                    RemotePacket::register_line(
                        out,
                        &cname[..clen],
                        cap_bits,
                        b"uint128",
                        u64::from(FIRST_CAP_REGISTER) + idx as u64,
                    );
                }
                idx += 1;
            }
            out.add(b"  </feature>\n");
        }
        out.add(b"</target>\n");
    }

    fn register_line(out: &mut Buffer, name: &[u8], bits: u64, kind: &[u8], number: u64) {
        out.add(b"    <reg name=\"");
        out.add(name);
        out.add(b"\" bitsize=\"");
        out.decimal(bits);
        out.add(b"\" type=\"");
        out.add(kind);
        out.add(b"\" regnum=\"");
        out.decimal(number);
        out.add(b"\"/>\n");
    }
}

pub struct Buffer {
    bytes: [u8; DESCRIPTION],
    length: usize,
}

impl Buffer {
    pub fn new() -> Buffer {
        Buffer {
            bytes: [0; DESCRIPTION],
            length: 0,
        }
    }

    pub fn add(&mut self, text: &[u8]) {
        let room = DESCRIPTION - self.length;
        let count = if text.len() < room { text.len() } else { room };
        self.bytes[self.length..self.length + count].copy_from_slice(&text[..count]);
        self.length += count;
    }

    pub fn byte(&mut self, byte: u8) {
        if self.length < DESCRIPTION {
            self.bytes[self.length] = byte;
            self.length += 1;
        }
    }

    pub fn decimal(&mut self, value: u64) {
        let mut digits = [0u8; 20];
        let count = number::decimal(value, &mut digits);
        self.add(&digits[..count]);
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn len(&self) -> usize {
        self.length
    }
}

pub fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub fn parse_hex(text: &[u8]) -> Option<u64> {
    if text.is_empty() || text.len() > 16 {
        return None;
    }
    let mut value = 0u64;
    let mut index = 0;
    while index < text.len() {
        value = (value << 4) | u64::from(hex_digit(text[index])?);
        index += 1;
    }
    Some(value)
}

pub fn parse_hex_bytes(text: &[u8], out: &mut [u8]) -> Option<usize> {
    if !text.len().is_multiple_of(2) || text.len() / 2 > out.len() {
        return None;
    }
    let mut index = 0;
    while index < text.len() / 2 {
        let high = hex_digit(text[2 * index])?;
        let low = hex_digit(text[2 * index + 1])?;
        out[index] = (high << 4) | low;
        index += 1;
    }
    Some(text.len() / 2)
}

fn little_endian_value(bytes: &[u8]) -> u64 {
    let mut value = 0u64;
    let mut index = bytes.len();
    while index > 0 {
        index -= 1;
        value = (value << 8) | u64::from(bytes[index]);
    }
    value
}

pub fn position(text: &[u8], byte: u8) -> Option<usize> {
    let mut index = 0;
    while index < text.len() {
        if text[index] == byte {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn starts_with(text: &[u8], prefix: &[u8]) -> bool {
    text.len() >= prefix.len() && &text[..prefix.len()] == prefix
}

fn register_name(prefix: u8, index: u64, out: &mut [u8; 8]) -> usize {
    out[0] = prefix;
    1 + number::decimal(index, &mut out[1..])
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct DebugListener {
    file: File,
    pending: ByteQueue,
    pub port: u16,
    sum: u8,
}

impl DebugListener {
    pub fn open(
        address: &[u8],
        protocol: &[u8],
        io: &mut Io<'_>,
        printer: &Status,
    ) -> Result<DebugListener, Error> {
        let mut full = Phrase::new();
        if position(address, b':').is_none() {
            full.add(b"127.0.0.1:");
        }
        full.add(address);
        let file = match io.system.listen(full.bytes(), Socket::Tcp) {
            Ok(file) => file,
            Err(code) => {
                let mut number = Number::new();
                number.signed(i64::from(code));
                return Err(Error::refused(
                    Phrase::of(&[
                        b"`",
                        full.bytes(),
                        b"` could not be listened on (error ",
                        number.bytes(),
                        b")",
                    ])
                    .bytes(),
                )
                .with_code(codes::FILE));
            }
        };
        io.opened(file);
        let port = match io.system.local_port(file) {
            Ok(port) => port,
            Err(code) => {
                let mut number = Number::new();
                number.signed(i64::from(code));
                return Err(Error::refused(
                    Phrase::of(&[b"the port is not known (error ", number.bytes(), b")"]).bytes(),
                ));
            }
        };
        let text = full.bytes();
        let mut colon = text.len();
        while colon > 0 && text[colon - 1] != b':' {
            colon -= 1;
        }
        let host = if colon > 0 { &text[..colon - 1] } else { text };
        let mut shown = Phrase::of(&[protocol, b" on ", host, b":"]);
        shown.decimal(u64::from(port));
        printer.status(io.system, b"Serving", shown.bytes());
        io.listen(file, Marks::OnEnd)?;
        Ok(DebugListener {
            file,
            pending: ByteQueue::EMPTY,
            port,
            sum: 0,
        })
    }

    pub fn stdio(io: &mut Io<'_>) -> Result<DebugListener, Error> {
        io.watch(File::INPUT, true)?;
        Ok(DebugListener {
            file: File::OUTPUT,
            pending: ByteQueue::EMPTY,
            port: 0,
            sum: 0,
        })
    }

    pub fn write(&mut self, bytes: &[u8]) {
        self.pending.push(bytes);
    }

    pub fn begin_packet(&mut self) {
        self.pending.push_byte(b'$');
        self.sum = 0;
    }

    pub fn packet_bytes(&mut self, data: &[u8]) {
        let mut index = 0;
        while index < data.len() {
            let byte = data[index];
            match byte {
                b'#' | b'$' | b'*' | ESCAPE => {
                    self.pending.push_byte(ESCAPE);
                    self.pending.push_byte(byte ^ 0x20);
                    self.sum = self.sum.wrapping_add(ESCAPE).wrapping_add(byte ^ 0x20);
                }
                _ => {
                    self.pending.push_byte(byte);
                    self.sum = self.sum.wrapping_add(byte);
                }
            }
            index += 1;
        }
    }

    pub fn packet_hex(&mut self, bytes: &[u8]) {
        let mut index = 0;
        while index < bytes.len() {
            let pair = hex_pair(bytes[index]);
            self.packet_bytes(&pair);
            index += 1;
        }
    }

    pub fn packet_number(&mut self, value: u64) {
        let mut digits = [0u8; 16];
        let count = number::hex(value, b"", &mut digits);
        self.packet_bytes(&digits[..count]);
    }

    pub fn end_packet(&mut self) {
        let pair = hex_pair(self.sum);
        self.pending.push_byte(b'#');
        self.pending.push(&pair);
    }

    pub fn packet(&mut self, data: &[u8]) {
        self.begin_packet();
        self.packet_bytes(data);
        self.end_packet();
    }

    pub fn flush(&mut self, outbox: &mut Outbox) {
        let mut piece = [0u8; CHUNK_BYTES];
        while !self.pending.is_empty() {
            let count = self.pending.take(&mut piece);
            outbox.write(self.file, &piece[..count]);
        }
    }

    pub fn release(&mut self) {
        self.pending.release();
    }
}

pub fn hex_pair(byte: u8) -> [u8; 2] {
    let digits = b"0123456789abcdef";
    [
        digits[usize::from(byte >> 4)],
        digits[usize::from(byte & 0xf)],
    ]
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Outgoing {
    request: Option<ControlRequest>,
    id: u64,
    hart: u64,
}

impl Outgoing {
    const EMPTY: Outgoing = Outgoing {
        request: None,
        id: 0,
        hart: 0,
    };
}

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

    pub fn is_live(&self) -> bool {
        false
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

    pub fn finish(&mut self, outbox: &mut Outbox) -> Result<ExitStatus, Error> {
        if let Some(listener) = &mut self.listener {
            listener.flush(outbox);
        }
        Ok(ExitStatus::Success)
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
                    self.command(&data[..length]);
                }
            }
        }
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

    fn command(&mut self, data: &[u8]) {
        if data.is_empty() {
            self.reply(b"");
            return;
        }
        let first = data[0];
        let rest = &data[1..];
        match first {
            b'?' => match self.ended {
                Some(code) => self.exit_reply(code),
                None => self.stop_reply(SIGNAL_TRAP),
            },
            b'c' | b's' => {
                if let Some(code) = self.ended {
                    self.exit_reply(code);
                    return;
                }
                if let Some(address) = parse_hex(rest) {
                    self.send(
                        ControlRequest::WriteRegister {
                            name: Name::new(b"pc"),
                            value: address,
                        },
                        AnswerPurpose::Ignore,
                    );
                }
                let request = if first == b'c' {
                    ControlRequest::Resume
                } else {
                    ControlRequest::Step { count: 1 }
                };
                self.waiting_for_stop = true;
                self.send(request, AnswerPurpose::Ignore);
            }
            b'D' => {
                self.send(ControlRequest::Resume, AnswerPurpose::Ignore);
                self.reply(b"OK");
            }
            b'g' => self.send(ControlRequest::ReadRegisters, AnswerPurpose::AllRegisters),
            b'G' => self.write_all_registers(rest),
            b'H' => {
                let split = if rest.is_empty() { 0 } else { 1 };
                let operation = &rest[..split];
                let thread = &rest[split..];
                let hart = if thread == b"0" || thread == b"-1" {
                    None
                } else {
                    match self.hart_of(thread) {
                        Some(hart) => Some(hart),
                        None => {
                            self.reply(b"E01");
                            return;
                        }
                    }
                };
                if operation == b"c" {
                    self.resumed = hart;
                } else if let Some(hart) = hart {
                    self.selected = hart;
                }
                self.reply(b"OK");
            }
            b'k' => self.stop(),
            b'm' => {
                let parsed = match position(rest, b',') {
                    Some(comma) => match (parse_hex(&rest[..comma]), parse_hex(&rest[comma + 1..]))
                    {
                        (Some(address), Some(length)) => Some((address, length)),
                        _ => None,
                    },
                    None => None,
                };
                match parsed {
                    Some((address, length)) => self.send(
                        ControlRequest::ReadMemory {
                            address,
                            length: length.min(MAXIMUM_MEMORY_LENGTH),
                        },
                        AnswerPurpose::Memory,
                    ),
                    None => self.reply(b"E01"),
                }
            }
            b'M' => self.write_memory(rest),
            b'p' => match parse_hex(rest) {
                Some(register)
                    if register <= self.pc_number()
                        || self.is_float_register(register)
                        || self.is_cap_register(register) =>
                {
                    self.send(
                        ControlRequest::ReadRegisters,
                        AnswerPurpose::OneRegister(register),
                    )
                }
                Some(register) if register >= FIRST_CSR => self.send(
                    ControlRequest::ReadCsr {
                        number: register - FIRST_CSR,
                    },
                    AnswerPurpose::Value,
                ),
                _ => self.reply(b"E01"),
            },
            b'P' => self.write_one_register(rest),
            b'q' if starts_with(rest, b"Rcmd,") => self.monitor(&rest[5..]),
            b'q' => self.query(rest),
            b'T' => match self.hart_of(rest) {
                Some(_) => self.reply(b"OK"),
                None => self.reply(b"E01"),
            },
            b'Z' | b'z' => self.breakpoint(first == b'Z', rest),
            _ => self.reply(b""),
        }
    }

    fn write_all_registers(&mut self, rest: &[u8]) {
        let mut bytes = [0u8; PACKET / 2];
        let count = match parse_hex_bytes(rest, &mut bytes) {
            Some(count) => count,
            None => {
                self.reply(b"E01");
                return;
            }
        };
        let width = self.width;
        let mut offset = 0;
        let mut name = [0u8; 8];
        let total = self.pc_number() + 1 + if self.float_width.is_some() { 32 } else { 0 };
        let mut index = 0;
        while index < total {
            let (length, size) = if index < self.pc_number() {
                (register_name(b'x', index, &mut name), width)
            } else if index == self.pc_number() {
                name[..2].copy_from_slice(b"pc");
                (2, width)
            } else {
                let float_width = match self.float_width {
                    Some(float_width) => float_width,
                    None => width,
                };
                (
                    register_name(b'f', index - self.pc_number() - 1, &mut name),
                    float_width,
                )
            };
            if offset + size > count {
                break;
            }
            let value = little_endian_value(&bytes[offset..offset + size]);
            offset += size;
            self.send(
                ControlRequest::WriteRegister {
                    name: Name::new(&name[..length]),
                    value,
                },
                AnswerPurpose::Ignore,
            );
            index += 1;
        }
        self.reply(b"OK");
    }

    fn write_memory(&mut self, rest: &[u8]) {
        let colon = match position(rest, b':') {
            Some(colon) => colon,
            None => {
                self.reply(b"E01");
                return;
            }
        };
        let place = &rest[..colon];
        let address = match position(place, b',') {
            Some(comma) => parse_hex(&place[..comma]),
            None => None,
        };
        let mut bytes = [0u8; PACKET / 2];
        let count = parse_hex_bytes(&rest[colon + 1..], &mut bytes);
        match (address, count) {
            (Some(address), Some(count)) => {
                self.requests.set_payload(&bytes[..count]);
                self.send(ControlRequest::WriteMemory { address }, AnswerPurpose::Okay);
            }
            _ => self.reply(b"E01"),
        }
    }

    fn write_one_register(&mut self, rest: &[u8]) {
        let parsed = match position(rest, b'=') {
            Some(equals) => {
                let mut bytes = [0u8; 16];
                match (
                    parse_hex(&rest[..equals]),
                    parse_hex_bytes(&rest[equals + 1..], &mut bytes),
                ) {
                    (Some(register), Some(count)) => {
                        Some((register, little_endian_value(&bytes[..count])))
                    }
                    _ => None,
                }
            }
            None => None,
        };
        let mut name = [0u8; 8];
        let request = match parsed {
            Some((register, value)) if register < self.pc_number() => {
                let length = register_name(b'x', register, &mut name);
                ControlRequest::WriteRegister {
                    name: Name::new(&name[..length]),
                    value,
                }
            }
            Some((register, value)) if register == self.pc_number() => {
                ControlRequest::WriteRegister {
                    name: Name::new(b"pc"),
                    value,
                }
            }
            Some((register, value)) if self.is_float_register(register) => {
                let length =
                    register_name(b'f', register - u64::from(FIRST_FLOAT_REGISTER), &mut name);
                ControlRequest::WriteRegister {
                    name: Name::new(&name[..length]),
                    value,
                }
            }
            Some((register, value)) if register >= FIRST_CSR => ControlRequest::WriteCsr {
                number: register - FIRST_CSR,
                value,
            },
            _ => {
                self.reply(b"E01");
                return;
            }
        };
        self.send(request, AnswerPurpose::Okay);
    }

    fn breakpoint(&mut self, add: bool, rest: &[u8]) {
        let first = position(rest, b',');
        let parsed = match first {
            Some(first) => {
                let after = &rest[first + 1..];
                match position(after, b',') {
                    Some(second) if position(&after[second + 1..], b',').is_none() => {
                        let kind = number::parse_decimal(&rest[..first], 255);
                        match (kind, parse_hex(&after[..second])) {
                            (Some(0 | 1), Some(address)) => Some(address),
                            _ => None,
                        }
                    }
                    _ => None,
                }
            }
            None => None,
        };
        match parsed {
            Some(address) => {
                let request = if add {
                    ControlRequest::AddBreakpoint { address }
                } else {
                    ControlRequest::RemoveBreakpoint { address }
                };
                self.send(request, AnswerPurpose::Okay);
            }
            None => self.reply(b""),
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

    fn is_float_register(&self, register: u64) -> bool {
        let first = u64::from(FIRST_FLOAT_REGISTER);
        self.float_width.is_some() && register >= first && register < first + 32
    }

    fn is_cap_register(&self, register: u64) -> bool {
        let first = u64::from(FIRST_CAP_REGISTER);
        let total = self.cap_kind.total_count(self.embedded) as u64;
        total > 0 && register >= first && register < first + total
    }

    fn pc_number(&self) -> u64 {
        if self.embedded { 16 } else { 32 }
    }

    fn monitor(&mut self, hex: &[u8]) {
        let mut command = [0u8; PACKET / 2];
        let count = match parse_hex_bytes(hex, &mut command) {
            Some(count) => count,
            None => 0,
        };
        let trimmed = cap_common::text::words::trim(&command[..count]);
        if trimmed == b"capabilities" {
            self.send(ControlRequest::ReadRegisters, AnswerPurpose::Capabilities);
        } else if starts_with(trimmed, b"cap ") || starts_with(trimmed, b"capabilities ") {
            let rest = if starts_with(trimmed, b"cap ") {
                cap_common::text::words::trim(&trimmed[4..])
            } else {
                cap_common::text::words::trim(&trimmed[13..])
            };
            match parse_cap_reg_name(self.cap_kind, self.embedded, rest) {
                Some(idx) => self.send(
                    ControlRequest::ReadRegisters,
                    AnswerPurpose::CapabilityOne(idx as u32),
                ),
                None => {
                    if let Some(listener) = &mut self.listener {
                        listener.begin_packet();
                        listener.packet_hex(b"unknown capability register\n");
                        listener.end_packet();
                    }
                }
            }
        } else if let Some(listener) = &mut self.listener {
            listener.begin_packet();
            listener.packet_hex(b"monitor commands: `capabilities`, `cap <REG>`\n");
            listener.end_packet();
        }
    }

    fn query(&mut self, rest: &[u8]) {
        let features: &[u8] = b"Xfer:features:read:target.xml:";
        if starts_with(rest, b"Supported") {
            self.reply(b"PacketSize=4000;qXfer:features:read+");
        } else if starts_with(rest, features) {
            let range = &rest[features.len()..];
            let mut description = Buffer::new();
            let float_bits = match self.float_width {
                Some(width) => Some((width * 8) as u32),
                None => None,
            };
            RemotePacket::target_description_with_caps(
                (self.width * 8) as u32,
                float_bits,
                self.embedded,
                self.cap_kind,
                &mut description,
            );
            let parsed = match position(range, b',') {
                Some(comma) => match (parse_hex(&range[..comma]), parse_hex(&range[comma + 1..])) {
                    (Some(offset), Some(length)) => Some((offset as usize, length as usize)),
                    _ => None,
                },
                None => None,
            };
            let (offset, length) = match parsed {
                Some(parsed) => parsed,
                None => {
                    self.reply(b"E01");
                    return;
                }
            };
            let size = description.len();
            let start = offset.min(size);
            let end = offset.saturating_add(length).min(size);
            let marker: &[u8] = if end == size { b"l" } else { b"m" };
            if let Some(listener) = &mut self.listener {
                listener.begin_packet();
                listener.packet_bytes(marker);
                listener.packet_bytes(&description.bytes()[start..end]);
                listener.end_packet();
            }
        } else if starts_with(rest, b"Attached") {
            self.reply(b"1");
        } else if rest == b"C" {
            let thread = self.selected + 1;
            if let Some(listener) = &mut self.listener {
                listener.begin_packet();
                listener.packet_bytes(b"QC");
                listener.packet_number(thread);
                listener.end_packet();
            }
        } else if rest == b"fThreadInfo" {
            let harts = self.harts;
            if let Some(listener) = &mut self.listener {
                listener.begin_packet();
                listener.packet_bytes(b"m");
                let mut thread = 1;
                while thread <= harts {
                    if thread > 1 {
                        listener.packet_bytes(b",");
                    }
                    listener.packet_number(thread);
                    thread += 1;
                }
                listener.end_packet();
            }
        } else if starts_with(rest, b"ThreadExtraInfo,") {
            match self.hart_of(&rest[16..]) {
                Some(hart) => {
                    let mut text = Phrase::of(&[b"hart "]);
                    text.decimal(hart);
                    if let Some(listener) = &mut self.listener {
                        listener.begin_packet();
                        listener.packet_hex(text.bytes());
                        listener.end_packet();
                    }
                }
                None => self.reply(b"E01"),
            }
        } else if rest == b"sThreadInfo" {
            self.reply(b"l");
        } else {
            self.reply(b"");
        }
    }

    fn reply(&mut self, text: &[u8]) {
        if let Some(listener) = &mut self.listener {
            listener.packet(text);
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
}

pub struct Requests {
    next_request: u64,
    pending: [(u64, AnswerPurpose); PENDING],
    pending_count: usize,
    queue: [Outgoing; QUEUE],
    queue_head: usize,
    queue_count: usize,
    payload: [u8; PACKET / 2],
    payload_length: usize,
    pub payload_queued: bool,
}

impl Requests {
    pub fn new() -> Requests {
        Requests {
            next_request: 0,
            pending: [(0, AnswerPurpose::Ignore); PENDING],
            pending_count: 0,
            queue: [Outgoing::EMPTY; QUEUE],
            queue_head: 0,
            queue_count: 0,
            payload: [0; PACKET / 2],
            payload_length: 0,
            payload_queued: false,
        }
    }

    pub fn count(&self) -> usize {
        self.queue_count
    }

    pub fn free(&self) -> usize {
        QUEUE - self.queue_count
    }

    pub fn set_payload(&mut self, bytes: &[u8]) {
        let count = if bytes.len() < self.payload.len() {
            bytes.len()
        } else {
            self.payload.len()
        };
        self.payload[..count].copy_from_slice(&bytes[..count]);
        self.payload_length = count;
        self.payload_queued = true;
    }

    pub fn send(&mut self, request: ControlRequest, purpose: AnswerPurpose, hart: u64) {
        self.next_request += 1;
        if purpose != AnswerPurpose::Ignore {
            self.add_pending(self.next_request, purpose);
        }
        self.enqueue(Outgoing {
            request: Some(request),
            id: self.next_request,
            hart,
        });
    }

    pub fn stop(&mut self) {
        self.enqueue(Outgoing {
            request: None,
            id: 0,
            hart: 0,
        });
    }

    fn enqueue(&mut self, outgoing: Outgoing) {
        if self.queue_count == QUEUE {
            return;
        }
        let at = (self.queue_head + self.queue_count) % QUEUE;
        self.queue[at] = outgoing;
        self.queue_count += 1;
    }

    pub fn pump(&mut self, outbox: &mut Outbox) {
        while self.queue_count > 0 && outbox.room() > 0 {
            let outgoing = self.queue[self.queue_head];
            self.queue_head = (self.queue_head + 1) % QUEUE;
            self.queue_count -= 1;
            match outgoing.request {
                Some(request) => {
                    let slot = request.to_message(outbox, b"control", outgoing.id);
                    outbox.integer(slot, b"hart", outgoing.hart);
                    if let ControlRequest::WriteMemory { .. } = request {
                        outbox.bytes(slot, b"bytes", &self.payload[..self.payload_length]);
                        self.payload_queued = false;
                    }
                }
                None => {
                    outbox.send(Stamp::Next, b"*", b"stop");
                }
            }
        }
    }

    fn add_pending(&mut self, request: u64, purpose: AnswerPurpose) {
        if self.pending_count == PENDING {
            let mut index = 1;
            while index < PENDING {
                self.pending[index - 1] = self.pending[index];
                index += 1;
            }
            self.pending_count -= 1;
        }
        self.pending[self.pending_count] = (request, purpose);
        self.pending_count += 1;
    }

    pub fn take_pending(&mut self, request: u64) -> Option<AnswerPurpose> {
        let mut index = 0;
        while index < self.pending_count {
            if self.pending[index].0 == request {
                let purpose = self.pending[index].1;
                let mut next = index + 1;
                while next < self.pending_count {
                    self.pending[next - 1] = self.pending[next];
                    next += 1;
                }
                self.pending_count -= 1;
                return Some(purpose);
            }
            index += 1;
        }
        None
    }
}

pub fn integer_or(outbox: &Outbox, slot: u16, name: &[u8], default: u64) -> u64 {
    match outbox.messages.integer_of(slot, name) {
        Some(value) => value,
        None => default,
    }
}
