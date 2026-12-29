// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::byte_stream::ByteStream;
use cap_common::text::number;

use crate::debug::capability::parse_cap_reg_name;
use crate::devices::stage::AnswerPurpose;
use crate::error::Phrase;
use crate::protocol::control::ControlRequest;
use crate::protocol::control::MAXIMUM_MEMORY_LENGTH;
use crate::protocol::message::Name;

use super::GdbStage;
use super::super::buffer::Buffer;
use super::super::remote_packet::RemotePacket;
use super::super::{
    FIRST_CSR, FIRST_FLOAT_REGISTER, PACKET, SIGNAL_TRAP, little_endian_value, parse_hex,
    parse_hex_bytes, register_name,
};

impl GdbStage {
    fn parse_breakpoint_cmd(&mut self, stream: &mut ByteStream<'_>) {
        let add = match stream.next() {
            Some(b'Z') => true,
            Some(b'z') => false,
            _ => {
                self.reply(b"");
                return;
            }
        };
        let kind_slice = stream.take_while(is_not_comma);
        if !stream.eat_byte(b',') {
            self.reply(b"");
            return;
        }
        let addr = GdbStage::parse_hex_value(stream);
        if !stream.eat_byte(b',') {
            self.reply(b"");
            return;
        }
        let rest_kind = stream.take_while(is_not_comma);
        if !stream.is_empty() || rest_kind.is_empty() {
            self.reply(b"");
            return;
        }
        let kind = number::parse_decimal(kind_slice, 255);
        match (kind, addr) {
            (Some(0 | 1), Some(address)) => {
                let request = if add {
                    ControlRequest::AddBreakpoint { address }
                } else {
                    ControlRequest::RemoveBreakpoint { address }
                };
                self.send(request, AnswerPurpose::Okay);
            }
            _ => self.reply(b""),
        }
    }

    pub(super) fn parse_command(&mut self, data: &[u8]) {
        let mut stream = ByteStream::new(data);
        match stream.peek() {
            None => self.reply(b""),
            Some(b'?') => self.parse_stop_reason(&mut stream),
            Some(b'c') => self.parse_continue_cmd(&mut stream),
            Some(b's') => self.parse_step_cmd(&mut stream),
            Some(b'D') => self.parse_detach_cmd(&mut stream),
            Some(b'g') => self.parse_read_regs_cmd(&mut stream),
            Some(b'G') => self.parse_write_regs_cmd(&mut stream),
            Some(b'H') => self.parse_thread_op_cmd(&mut stream),
            Some(b'k') => self.parse_kill_cmd(&mut stream),
            Some(b'm') => self.parse_read_mem_cmd(&mut stream),
            Some(b'M') => self.parse_write_mem_cmd(&mut stream),
            Some(b'p') => self.parse_read_reg_cmd(&mut stream),
            Some(b'P') => self.parse_write_reg_cmd(&mut stream),
            Some(b'q') => self.parse_query_cmd(&mut stream),
            Some(b'T') => self.parse_thread_alive_cmd(&mut stream),
            Some(b'Z') | Some(b'z') => self.parse_breakpoint_cmd(&mut stream),
            Some(_) => self.reply(b""),
        }
    }

    fn parse_continue_cmd(&mut self, stream: &mut ByteStream<'_>) {
        let _ = stream.eat_byte(b'c');
        if let Some(code) = self.ended {
            self.exit_reply(code);
            return;
        }
        if let Some(address) = GdbStage::parse_hex_value(stream)
            && stream.is_empty()
        {
            self.send(
                ControlRequest::WriteRegister {
                    name: Name::new(b"pc"),
                    value: address,
                },
                AnswerPurpose::Ignore,
            );
        }
        self.waiting_for_stop = true;
        self.send(ControlRequest::Resume, AnswerPurpose::Ignore);
    }

    fn parse_detach_cmd(&mut self, stream: &mut ByteStream<'_>) {
        let _ = stream.eat_byte(b'D');
        self.send(ControlRequest::Resume, AnswerPurpose::Ignore);
        self.reply(b"OK");
    }

    fn parse_hex_bytes(stream: &mut ByteStream<'_>, out: &mut [u8]) -> Option<usize> {
        let slice = stream.remaining();
        let count = parse_hex_bytes(slice, out)?;
        let _ = stream.advance(slice.len());
        Some(count)
    }

    fn parse_hex_value(stream: &mut ByteStream<'_>) -> Option<u64> {
        let mark = *stream;
        let digits = stream.take_while(is_hex_digit);
        match parse_hex(digits) {
            Some(v) => Some(v),
            None => {
                *stream = mark;
                None
            }
        }
    }

    fn parse_kill_cmd(&mut self, stream: &mut ByteStream<'_>) {
        let _ = stream.eat_byte(b'k');
        self.stop();
    }

    fn parse_query_cmd(&mut self, stream: &mut ByteStream<'_>) {
        let _ = stream.eat_byte(b'q');
        if stream.starts_with(b"Rcmd,") {
            self.parse_rcmd_query(stream);
        } else if stream.starts_with(b"Xfer:features:read:target.xml:") {
            self.parse_xfer_query(stream);
        } else if stream.starts_with(b"ThreadExtraInfo,") {
            self.parse_thread_extra_query(stream);
        } else if stream.starts_with(b"Supported") {
            self.reply(b"PacketSize=4000;qXfer:features:read+");
        } else if stream.starts_with(b"Attached") {
            self.reply(b"1");
        } else if stream.remaining() == b"C" {
            let thread = self.selected + 1;
            if let Some(listener) = &mut self.listener {
                listener.begin_packet();
                listener.packet_bytes(b"QC");
                listener.packet_number(thread);
                listener.end_packet();
            }
        } else if stream.remaining() == b"fThreadInfo" {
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
        } else if stream.remaining() == b"sThreadInfo" {
            self.reply(b"l");
        } else {
            self.reply(b"");
        }
    }

    fn parse_rcmd_query(&mut self, stream: &mut ByteStream<'_>) {
        let _ = stream.eat(b"Rcmd,");
        let mut command = [0u8; PACKET / 2];
        let count = match GdbStage::parse_hex_bytes(stream, &mut command) {
            Some(count) => count,
            None => 0,
        };
        let trimmed = cap_common::text::words::trim(&command[..count]);
        if trimmed == b"capabilities" {
            self.send(ControlRequest::ReadRegisters, AnswerPurpose::Capabilities);
        } else if trimmed.starts_with(b"cap ") || trimmed.starts_with(b"capabilities ") {
            let rest = if trimmed.starts_with(b"cap ") {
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

    fn parse_read_mem_cmd(&mut self, stream: &mut ByteStream<'_>) {
        let _ = stream.eat_byte(b'm');
        let address = GdbStage::parse_hex_value(stream);
        let ok_comma = stream.eat_byte(b',');
        let length = GdbStage::parse_hex_value(stream);
        match (address, ok_comma, length, stream.is_empty()) {
            (Some(address), true, Some(length), true) => self.send(
                ControlRequest::ReadMemory {
                    address,
                    length: length.min(MAXIMUM_MEMORY_LENGTH),
                },
                AnswerPurpose::Memory,
            ),
            _ => self.reply(b"E01"),
        }
    }

    fn parse_read_reg_cmd(&mut self, stream: &mut ByteStream<'_>) {
        let _ = stream.eat_byte(b'p');
        let reg = match GdbStage::parse_hex_value(stream) {
            Some(r) if stream.is_empty() => Some(r),
            _ => None,
        };
        match reg {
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
        }
    }

    fn parse_read_regs_cmd(&mut self, stream: &mut ByteStream<'_>) {
        let _ = stream.eat_byte(b'g');
        self.send(ControlRequest::ReadRegisters, AnswerPurpose::AllRegisters);
    }

    fn parse_step_cmd(&mut self, stream: &mut ByteStream<'_>) {
        let _ = stream.eat_byte(b's');
        if let Some(code) = self.ended {
            self.exit_reply(code);
            return;
        }
        if let Some(address) = GdbStage::parse_hex_value(stream)
            && stream.is_empty()
        {
            self.send(
                ControlRequest::WriteRegister {
                    name: Name::new(b"pc"),
                    value: address,
                },
                AnswerPurpose::Ignore,
            );
        }
        self.waiting_for_stop = true;
        self.send(ControlRequest::Step { count: 1 }, AnswerPurpose::Ignore);
    }

    fn parse_stop_reason(&mut self, stream: &mut ByteStream<'_>) {
        let _ = stream.eat_byte(b'?');
        match self.ended {
            Some(code) => self.exit_reply(code),
            None => self.stop_reply(SIGNAL_TRAP),
        }
    }

    fn parse_thread_alive_cmd(&mut self, stream: &mut ByteStream<'_>) {
        let _ = stream.eat_byte(b'T');
        match self.hart_of(stream.remaining()) {
            Some(_) => self.reply(b"OK"),
            None => self.reply(b"E01"),
        }
    }

    fn parse_thread_extra_query(&mut self, stream: &mut ByteStream<'_>) {
        let _ = stream.eat(b"ThreadExtraInfo,");
        match self.hart_of(stream.remaining()) {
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
    }

    fn parse_thread_id(&self, stream: &mut ByteStream<'_>) -> Result<Option<u64>, ()> {
        let thread = stream.remaining();
        if thread == b"0" || thread == b"-1" {
            let _ = stream.advance(thread.len());
            return Ok(None);
        }
        match self.hart_of(thread) {
            Some(hart) => {
                let _ = stream.advance(thread.len());
                Ok(Some(hart))
            }
            None => Err(()),
        }
    }

    fn parse_thread_op_cmd(&mut self, stream: &mut ByteStream<'_>) {
        let _ = stream.eat_byte(b'H');
        let op = stream.next();
        let hart = match self.parse_thread_id(stream) {
            Ok(h) => h,
            Err(()) => {
                self.reply(b"E01");
                return;
            }
        };
        if op == Some(b'c') {
            self.resumed = hart;
        } else if let Some(hart) = hart {
            self.selected = hart;
        }
        self.reply(b"OK");
    }

    fn parse_write_mem_cmd(&mut self, stream: &mut ByteStream<'_>) {
        let _ = stream.eat_byte(b'M');
        let address = GdbStage::parse_hex_value(stream);
        if !stream.eat_byte(b',') {
            self.reply(b"E01");
            return;
        }
        let _len = stream.take_while(is_not_colon);
        if !stream.eat_byte(b':') {
            self.reply(b"E01");
            return;
        }
        let mut bytes = [0u8; PACKET / 2];
        let count = GdbStage::parse_hex_bytes(stream, &mut bytes);
        match (address, count) {
            (Some(address), Some(count)) => {
                self.requests.set_payload(&bytes[..count]);
                self.send(ControlRequest::WriteMemory { address }, AnswerPurpose::Okay);
            }
            _ => self.reply(b"E01"),
        }
    }

    fn parse_write_reg_cmd(&mut self, stream: &mut ByteStream<'_>) {
        let _ = stream.eat_byte(b'P');
        let register = GdbStage::parse_hex_value(stream);
        let ok_eq = stream.eat_byte(b'=');
        let mut bytes = [0u8; 16];
        let parsed = if ok_eq {
            match (register, GdbStage::parse_hex_bytes(stream, &mut bytes)) {
                (Some(register), Some(count)) => {
                    Some((register, little_endian_value(&bytes[..count])))
                }
                _ => None,
            }
        } else {
            None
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

    fn parse_write_regs_cmd(&mut self, stream: &mut ByteStream<'_>) {
        let _ = stream.eat_byte(b'G');
        let mut bytes = [0u8; PACKET / 2];
        let count = match GdbStage::parse_hex_bytes(stream, &mut bytes) {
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

    fn parse_xfer_query(&mut self, stream: &mut ByteStream<'_>) {
        let _ = stream.eat(b"Xfer:features:read:target.xml:");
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
        let offset = GdbStage::parse_hex_value(stream);
        let ok_comma = stream.eat_byte(b',');
        let length = GdbStage::parse_hex_value(stream);
        let (offset, length) = match (offset, ok_comma, length, stream.is_empty()) {
            (Some(offset), true, Some(length), true) => (offset as usize, length as usize),
            _ => {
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
    }
}

fn is_hex_digit(b: u8) -> bool {
    b.is_ascii_hexdigit()
}

fn is_not_colon(b: u8) -> bool {
    b != b':'
}

fn is_not_comma(b: u8) -> bool {
    b != b','
}
