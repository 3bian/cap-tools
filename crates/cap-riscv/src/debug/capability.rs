// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod cap_kind;
pub mod decoded_capability;

use cap_common::text::number;

pub use crate::debug::capability::cap_kind::CapKind;
pub use crate::debug::capability::decoded_capability::DecodedCapability;
use crate::protocol::message::Messages;

pub const CHERIOT_ENTRY_BYTES: usize = 9;
pub const MAX_CAP_REGISTERS: usize = 37;
pub const MAX_RAW_BYTES: usize = 640;
pub const RVY_ENTRY_BYTES: usize = 17;

const CAP_ALIASES: [(&[u8], usize); 32] = [
    (b"cnull", 0),
    (b"cra", 1),
    (b"csp", 2),
    (b"cgp", 3),
    (b"ctp", 4),
    (b"ct0", 5),
    (b"ct1", 6),
    (b"ct2", 7),
    (b"cfp", 8),
    (b"cs0", 8),
    (b"cs1", 9),
    (b"ca0", 10),
    (b"ca1", 11),
    (b"ca2", 12),
    (b"ca3", 13),
    (b"ca4", 14),
    (b"ca5", 15),
    (b"ca6", 16),
    (b"ca7", 17),
    (b"cs2", 18),
    (b"cs3", 19),
    (b"cs4", 20),
    (b"cs5", 21),
    (b"cs6", 22),
    (b"cs7", 23),
    (b"cs8", 24),
    (b"cs9", 25),
    (b"cs10", 26),
    (b"cs11", 27),
    (b"ct3", 28),
    (b"ct4", 29),
    (b"ct5", 30),
];

pub fn cap_reg_name(kind: CapKind, embedded: bool, index: usize, out: &mut [u8; 12]) -> usize {
    let gprs = kind.gpr_count(embedded);
    if index < gprs {
        out[0] = b'c';
        return 1 + number::decimal(index as u64, &mut out[1..]);
    }
    let special: &[u8] = match kind {
        CapKind::Rv64y => match index - gprs {
            0 => b"pcc",
            1 => b"ddc",
            _ => return 0,
        },
        CapKind::Cheriot => match index - gprs {
            0 => b"pcc",
            1 => b"mtcc",
            2 => b"mtdc",
            3 => b"mepcc",
            4 => b"mscratchc",
            _ => return 0,
        },
        CapKind::None => return 0,
    };
    out[..special.len()].copy_from_slice(special);
    special.len()
}

pub fn decode_from_message(
    messages: &Messages,
    slot: u16,
    index: usize,
) -> Option<DecodedCapability> {
    let mut fbuf = [0u8; 16];
    let flen = messages.text_of(slot, b"cap-format", &mut fbuf)?;
    let kind = CapKind::from_format(&fbuf[..flen]);
    let entry_size = kind.entry_bytes();
    if entry_size == 0 {
        return None;
    }
    let mut raw = [0u8; MAX_RAW_BYTES];
    let rlen = messages.bytes_of(slot, b"cap-raw", &mut raw)?;
    let off = index * entry_size;
    if off + entry_size > rlen {
        return None;
    }
    let tag = raw[off] != 0;
    match kind {
        CapKind::Rv64y => {
            let addr = read_le_u64(&raw[off + 1..off + 9]);
            let meta = read_le_u64(&raw[off + 9..off + 17]);
            Some(DecodedCapability::from_rvy(tag, addr, meta))
        }
        CapKind::Cheriot => {
            let encoded = read_le_u64(&raw[off + 1..off + 9]);
            Some(DecodedCapability::from_cheriot(tag, encoded))
        }
        CapKind::None => None,
    }
}

pub fn message_cap_info(messages: &Messages, slot: u16) -> (CapKind, usize) {
    let mut fbuf = [0u8; 16];
    let flen = match messages.text_of(slot, b"cap-format", &mut fbuf) {
        Some(n) => n,
        None => return (CapKind::None, 0),
    };
    let kind = CapKind::from_format(&fbuf[..flen]);
    let entry_size = kind.entry_bytes();
    if entry_size == 0 {
        return (CapKind::None, 0);
    }
    let rlen = match messages.length_of(slot, b"cap-raw") {
        Some(n) => n,
        None => return (CapKind::None, 0),
    };
    (kind, rlen / entry_size)
}

pub fn parse_cap_reg_name(kind: CapKind, embedded: bool, name: &[u8]) -> Option<usize> {
    let gprs = kind.gpr_count(embedded);
    if name.len() >= 2 && name[0] == b'c' && name[1].is_ascii_digit() {
        let idx = number::parse_decimal(&name[1..], 31)? as usize;
        if idx < gprs {
            return Some(idx);
        }
        return None;
    }
    if name == b"ct6" && 31 < gprs {
        return Some(31);
    }
    let mut i = 0;
    while i < CAP_ALIASES.len() {
        if CAP_ALIASES[i].0 == name {
            let idx = CAP_ALIASES[i].1;
            if idx < gprs {
                return Some(idx);
            }
            return None;
        }
        i += 1;
    }
    match kind {
        CapKind::Rv64y => {
            if name == b"pcc" {
                Some(gprs)
            } else if name == b"ddc" {
                Some(gprs + 1)
            } else {
                None
            }
        }
        CapKind::Cheriot => {
            if name == b"pcc" {
                Some(gprs)
            } else if name == b"mtcc" {
                Some(gprs + 1)
            } else if name == b"mtdc" {
                Some(gprs + 2)
            } else if name == b"mepcc" {
                Some(gprs + 3)
            } else if name == b"mscratchc" {
                Some(gprs + 4)
            } else {
                None
            }
        }
        CapKind::None => None,
    }
}

pub fn push_hex_u128(out: &mut [u8], pos: &mut usize, value: u128) {
    push_bytes(out, pos, b"0x");
    if value == 0 {
        push_bytes(out, pos, b"0");
        return;
    }
    let digits = b"0123456789abcdef";
    let mut tmp = [0u8; 32];
    let mut len = 0usize;
    let mut v = value;
    while v > 0 && len < tmp.len() {
        tmp[len] = digits[(v & 0xf) as usize];
        v >>= 4;
        len += 1;
    }
    while len > 0 {
        len -= 1;
        if *pos < out.len() {
            out[*pos] = tmp[len];
            *pos += 1;
        }
    }
}

pub fn push_hex_u64(out: &mut [u8], pos: &mut usize, value: u64) {
    let mut buf = [0u8; 20];
    let n = number::hex(value, b"0x", &mut buf);
    push_bytes(out, pos, &buf[..n]);
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > haystack.len() {
        return false;
    }
    let mut i = 0;
    while i + needle.len() <= haystack.len() {
        if &haystack[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

fn push_bytes(out: &mut [u8], pos: &mut usize, text: &[u8]) {
    let mut i = 0;
    while i < text.len() && *pos < out.len() {
        out[*pos] = text[i];
        *pos += 1;
        i += 1;
    }
}

fn push_hex_fixed(out: &mut [u8], pos: &mut usize, value: u64, width: usize) {
    let digits = b"0123456789abcdef";
    let mut i = 0;
    while i < width {
        let shift = (width - 1 - i) * 4;
        if *pos < out.len() {
            out[*pos] = digits[((value >> shift) & 0xf) as usize];
            *pos += 1;
        }
        i += 1;
    }
}

fn read_le_u64(bytes: &[u8]) -> u64 {
    u64::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ])
}
