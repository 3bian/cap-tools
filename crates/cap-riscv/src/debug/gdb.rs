// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod buffer;
pub mod debug_listener;
pub mod gdb_stage;
pub mod remote_packet;
pub mod requests;

use cap_common::text::number;

pub use crate::debug::gdb::buffer::Buffer;
pub use crate::debug::gdb::debug_listener::DebugListener;
pub use crate::debug::gdb::gdb_stage::GdbStage;
pub use crate::debug::gdb::remote_packet::RemotePacket;
pub use crate::debug::gdb::requests::Requests;
use crate::transport::Outbox;

pub const FIRST_CAP_REGISTER: u32 = 4161;
pub const FIRST_FLOAT_REGISTER: u32 = 33;
pub const FLOAT_CONTROL_REGISTER: u32 = 68;
pub const PACKET: usize = 32 * 1024;

const DESCRIPTION: usize = 16384;
const ESCAPE: u8 = 0x7d;
const FIRST_CSR: u64 = 65;
const FLOAT_REGISTER_NAMES: [&[u8]; 32] = [
    b"ft0", b"ft1", b"ft2", b"ft3", b"ft4", b"ft5", b"ft6", b"ft7", b"fs0", b"fs1", b"fa0", b"fa1",
    b"fa2", b"fa3", b"fa4", b"fa5", b"fa6", b"fa7", b"fs2", b"fs3", b"fs4", b"fs5", b"fs6", b"fs7",
    b"fs8", b"fs9", b"fs10", b"fs11", b"ft8", b"ft9", b"ft10", b"ft11",
];
const INTERRUPT: u8 = 0x03;
const LISTEN: usize = 256;
const PACKET_MOST: usize = 66;
const PENDING: usize = QUEUE;
const QUEUE: usize = 160;
const REGISTER_NAMES: [&[u8]; 32] = [
    b"zero", b"ra", b"sp", b"gp", b"tp", b"t0", b"t1", b"t2", b"fp", b"s1", b"a0", b"a1", b"a2",
    b"a3", b"a4", b"a5", b"a6", b"a7", b"s2", b"s3", b"s4", b"s5", b"s6", b"s7", b"s8", b"s9",
    b"s10", b"s11", b"t3", b"t4", b"t5", b"t6",
];
const SIGNAL_INTERRUPT: u8 = 2;
const SIGNAL_TRAP: u8 = 5;

pub fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub fn hex_pair(byte: u8) -> [u8; 2] {
    let digits = b"0123456789abcdef";
    [
        digits[usize::from(byte >> 4)],
        digits[usize::from(byte & 0xf)],
    ]
}

pub fn integer_or(outbox: &Outbox, slot: u16, name: &[u8], default: u64) -> u64 {
    match outbox.messages.integer_of(slot, name) {
        Some(value) => value,
        None => default,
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

fn little_endian_value(bytes: &[u8]) -> u64 {
    let mut value = 0u64;
    let mut index = bytes.len();
    while index > 0 {
        index -= 1;
        value = (value << 8) | u64::from(bytes[index]);
    }
    value
}

fn register_name(prefix: u8, index: u64, out: &mut [u8; 8]) -> usize {
    out[0] = prefix;
    1 + number::decimal(index, &mut out[1..])
}

fn starts_with(text: &[u8], prefix: &[u8]) -> bool {
    text.len() >= prefix.len() && &text[..prefix.len()] == prefix
}
