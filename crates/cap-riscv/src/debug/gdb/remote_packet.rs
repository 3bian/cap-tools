// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::byte_stream::ByteStream;

use crate::debug::capability::{CapKind, cap_reg_name};
use crate::devices::byte_queue::ByteQueue;

use super::buffer::Buffer;
use super::{
    ESCAPE, FIRST_CAP_REGISTER, FIRST_FLOAT_REGISTER, FLOAT_CONTROL_REGISTER,
    FLOAT_REGISTER_NAMES, INTERRUPT, PACKET, REGISTER_NAMES, hex_digit,
};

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
            let mut one = ByteStream::new(&first);
            if let Some(pkt) = RemotePacket::parse_frame(&mut one, buffer, data) {
                return Some(pkt);
            }
            if first[0] == b'$' {
                return None;
            }
            buffer.skip(1);
        }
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

    fn parse_ack(stream: &mut ByteStream<'_>) -> bool {
        stream.eat_byte(b'+')
    }

    fn parse_checksum(stream: &mut ByteStream<'_>) -> Option<u8> {
        let high = hex_digit(stream.next()?)?;
        let low = hex_digit(stream.next()?)?;
        Some((high << 4) | low)
    }

    fn parse_escaped_byte(stream: &mut ByteStream<'_>) -> Option<u8> {
        if !stream.eat_byte(ESCAPE) {
            return None;
        }
        let next = match stream.next() {
            Some(b) => b,
            None => 0,
        };
        Some(next ^ 0x20)
    }

    fn parse_frame(
        stream: &mut ByteStream<'_>,
        buffer: &mut ByteQueue,
        data: &mut [u8],
    ) -> Option<RemotePacket> {
        if RemotePacket::parse_ack(stream) {
            buffer.skip(1);
            return Some(RemotePacket::Acknowledged);
        }
        if RemotePacket::parse_nak(stream) {
            buffer.skip(1);
            return Some(RemotePacket::Refused);
        }
        if RemotePacket::parse_interrupt(stream) {
            buffer.skip(1);
            return Some(RemotePacket::Interrupt);
        }
        if stream.peek() == Some(b'$') {
            return RemotePacket::parse_packet(buffer, data);
        }
        None
    }

    fn parse_interrupt(stream: &mut ByteStream<'_>) -> bool {
        stream.eat_byte(INTERRUPT)
    }

    fn parse_nak(stream: &mut ByteStream<'_>) -> bool {
        stream.eat_byte(b'-')
    }

    fn parse_packet(buffer: &mut ByteQueue, data: &mut [u8]) -> Option<RemotePacket> {
        let mut scan = [0u8; PACKET + 3];
        let count = buffer.peek(0, &mut scan);
        let mut stream = ByteStream::new(&scan[..count]);
        if !stream.eat_byte(b'$') {
            return None;
        }
        let body_start = stream.offset();
        let body_raw = stream.take_while(is_not_hash);
        if stream.peek() != Some(b'#') {
            if count == scan.len() {
                buffer.skip(count);
                return Some(RemotePacket::Damaged);
            }
            return None;
        }
        if stream.remaining_len() < 3 {
            return None;
        }
        let _ = stream.eat_byte(b'#');
        let given = RemotePacket::parse_checksum(&mut stream);
        let consumed = stream.offset();
        buffer.skip(consumed);
        let _ = body_start;
        if given != Some(RemotePacket::checksum(body_raw)) {
            return Some(RemotePacket::Damaged);
        }
        let mut body_stream = ByteStream::new(body_raw);
        let length = RemotePacket::parse_packet_body(&mut body_stream, data);
        Some(RemotePacket::Packet(length))
    }

    fn parse_packet_body(stream: &mut ByteStream<'_>, data: &mut [u8]) -> usize {
        let mut length = 0;
        while !stream.is_empty() && length < data.len() {
            if let Some(unescaped) = RemotePacket::parse_escaped_byte(stream) {
                data[length] = unescaped;
            } else if let Some(b) = stream.next() {
                data[length] = b;
            } else {
                break;
            }
            length += 1;
        }
        length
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

fn is_not_hash(b: u8) -> bool {
    b != b'#'
}
