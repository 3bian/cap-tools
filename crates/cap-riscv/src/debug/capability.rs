// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::number;
use cap_common_riscv::capability::cheriot::Capability as CheriotCap;
use cap_common_riscv::capability::y::Capability as Y128;

use crate::protocol::message::Messages;

pub const RVY_ENTRY_BYTES: usize = 17;
pub const CHERIOT_ENTRY_BYTES: usize = 9;
pub const MAX_CAP_REGISTERS: usize = 37;
pub const MAX_RAW_BYTES: usize = 640;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum CapKind {
    None,
    Rv64y,
    Cheriot,
}

impl CapKind {
    pub fn from_isa(isa: &[u8]) -> CapKind {
        if contains(isa, b"xcheriot") {
            return CapKind::Cheriot;
        }
        if isa.len() > 4 && &isa[..4] == b"rv64" {
            let mut i = 4;
            while i < isa.len() && isa[i] != b'_' && isa[i] != b'-' {
                if isa[i] == b'y' {
                    return CapKind::Rv64y;
                }
                i += 1;
            }
        }
        CapKind::None
    }

    pub fn from_format(format: &[u8]) -> CapKind {
        if format == b"rvy" {
            CapKind::Rv64y
        } else if format == b"cheriot" {
            CapKind::Cheriot
        } else {
            CapKind::None
        }
    }

    pub fn entry_bytes(self) -> usize {
        match self {
            CapKind::Rv64y => RVY_ENTRY_BYTES,
            CapKind::Cheriot => CHERIOT_ENTRY_BYTES,
            CapKind::None => 0,
        }
    }

    pub fn type_name(self) -> &'static [u8] {
        match self {
            CapKind::Rv64y => b"rv64y_capability",
            CapKind::Cheriot => b"cheriot_capability",
            CapKind::None => b"capability",
        }
    }

    pub fn gpr_count(self, embedded: bool) -> usize {
        match self {
            CapKind::Rv64y => 32,
            CapKind::Cheriot => {
                if embedded {
                    16
                } else {
                    32
                }
            }
            CapKind::None => 0,
        }
    }

    pub fn total_count(self, embedded: bool) -> usize {
        match self {
            CapKind::Rv64y => 34, // c0..c31, pcc, ddc
            CapKind::Cheriot => self.gpr_count(embedded) + 5, // c0..cN, pcc, mtcc, mtdc, mepcc, mscratchc
            CapKind::None => 0,
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct DecodedCapability {
    pub kind: CapKind,
    pub tag: bool,
    pub addr: u64,
    pub base: u64,
    pub top: u128,
    pub length: u128,
    pub perms: [u8; 32],
    pub perms_len: usize,
    pub perms_bits: u64,
    pub otype: u32,
    pub sealed: bool,
    pub malformed: bool,
    pub raw_lo: u64,
    pub raw_hi: u64,
}

impl DecodedCapability {
    pub fn from_rvy(tag: bool, address: u64, metadata: u64) -> DecodedCapability {
        let cap = Y128::from_parts(tag, metadata, address);
        let malformed = cap.is_malformed();
        let (base, top, length) = match cap.bounds() {
            Some(b) => (b.base, b.top, b.top.saturating_sub(u128::from(b.base))),
            None => (0, 0, 0),
        };
        let mut perms = [0u8; 32];
        let mut plen = 0usize;
        if malformed {
            push_bytes(&mut perms, &mut plen, b"malformed");
        } else {
            let p = cap.permissions();
            if p.read {
                push_bytes(&mut perms, &mut plen, b"R");
            }
            if p.write {
                push_bytes(&mut perms, &mut plen, b"W");
            }
            if p.capability {
                push_bytes(&mut perms, &mut plen, b"C");
            }
            if p.execute {
                push_bytes(&mut perms, &mut plen, b"X");
            }
            if p.load_mutable {
                push_bytes(&mut perms, &mut plen, b"Lm");
            }
            if p.access_system_registers {
                push_bytes(&mut perms, &mut plen, b"Asr");
            }
            if p.store_local {
                push_bytes(&mut perms, &mut plen, b"Sl");
            }
            if p.load_global {
                push_bytes(&mut perms, &mut plen, b"Lg");
            }
            if plen == 0 {
                push_bytes(&mut perms, &mut plen, b"-");
            }
        }
        let sealed = cap.is_sealed();
        DecodedCapability {
            kind: CapKind::Rv64y,
            tag,
            addr: address,
            base,
            top,
            length,
            perms,
            perms_len: plen,
            perms_bits: cap.packed_permissions(),
            otype: if sealed { 1 } else { 0 },
            sealed,
            malformed,
            raw_lo: address,
            raw_hi: metadata,
        }
    }

    pub fn from_cheriot(tag: bool, encoded: u64) -> DecodedCapability {
        let cap = CheriotCap::decode(tag, encoded);
        let bounds = cap.bounds();
        let mut perms = [0u8; 32];
        let mut plen = 0usize;
        if cap.global {
            push_bytes(&mut perms, &mut plen, b"G");
        }
        if cap.load {
            push_bytes(&mut perms, &mut plen, b"R");
        }
        if cap.store {
            push_bytes(&mut perms, &mut plen, b"W");
        }
        if cap.load_store_capability {
            push_bytes(&mut perms, &mut plen, b"c");
        }
        if cap.load_mutable {
            push_bytes(&mut perms, &mut plen, b"m");
        }
        if cap.load_global {
            push_bytes(&mut perms, &mut plen, b"g");
        }
        if cap.store_local {
            push_bytes(&mut perms, &mut plen, b"l");
        }
        if cap.execute {
            push_bytes(&mut perms, &mut plen, b"X");
        }
        if cap.access_system_registers {
            push_bytes(&mut perms, &mut plen, b"a");
        }
        if cap.seal {
            push_bytes(&mut perms, &mut plen, b"S");
        }
        if cap.unseal {
            push_bytes(&mut perms, &mut plen, b"U");
        }
        if cap.user0 {
            push_bytes(&mut perms, &mut plen, b"0");
        }
        if plen == 0 {
            push_bytes(&mut perms, &mut plen, b"-");
        }
        DecodedCapability {
            kind: CapKind::Cheriot,
            tag,
            addr: u64::from(cap.address),
            base: bounds.base,
            top: u128::from(bounds.top),
            length: u128::from(cap.length()),
            perms,
            perms_len: plen,
            perms_bits: u64::from(cap.permissions()),
            otype: cap.object_type,
            sealed: cap.is_sealed(),
            malformed: false,
            raw_lo: encoded,
            raw_hi: 0,
        }
    }

    pub fn perms_bytes(&self) -> &[u8] {
        &self.perms[..self.perms_len]
    }

    pub fn encode_gdb_bytes(&self, out: &mut [u8; 17]) -> usize {
        match self.kind {
            CapKind::Rv64y => {
                out[0..8].copy_from_slice(&self.raw_lo.to_le_bytes());
                out[8..16].copy_from_slice(&self.raw_hi.to_le_bytes());
                out[16] = u8::from(self.tag);
                17
            }
            CapKind::Cheriot => {
                out[0..8].copy_from_slice(&self.raw_lo.to_le_bytes());
                out[8] = u8::from(self.tag);
                9
            }
            CapKind::None => 0,
        }
    }

    pub fn format_summary(&self, out: &mut [u8]) -> usize {
        let mut n = 0usize;
        push_bytes(out, &mut n, b"tag=");
        push_bytes(out, &mut n, if self.tag { b"1" } else { b"0" });
        push_bytes(out, &mut n, b" addr=");
        push_hex_u64(out, &mut n, self.addr);
        push_bytes(out, &mut n, b" base=");
        push_hex_u64(out, &mut n, self.base);
        push_bytes(out, &mut n, b" length=");
        push_hex_u128(out, &mut n, self.length);
        push_bytes(out, &mut n, b" perms=");
        push_bytes(out, &mut n, self.perms_bytes());
        push_bytes(out, &mut n, b" otype=");
        push_hex_u64(out, &mut n, u64::from(self.otype));
        push_bytes(out, &mut n, b" sealed=");
        push_bytes(out, &mut n, if self.sealed { b"true" } else { b"false" });
        n
    }

    pub fn format_raw_hex(&self, out: &mut [u8; 40]) -> usize {
        let mut n = 0usize;
        push_bytes(out, &mut n, b"0x");
        match self.kind {
            CapKind::Rv64y => {
                push_hex_fixed(out, &mut n, self.raw_hi, 16);
                push_hex_fixed(out, &mut n, self.raw_lo, 16);
            }
            CapKind::Cheriot => {
                push_hex_fixed(out, &mut n, self.raw_lo, 16);
            }
            CapKind::None => {}
        }
        n
    }
}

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

fn read_le_u64(bytes: &[u8]) -> u64 {
    u64::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ])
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

pub fn push_hex_u64(out: &mut [u8], pos: &mut usize, value: u64) {
    let mut buf = [0u8; 20];
    let n = number::hex(value, b"0x", &mut buf);
    push_bytes(out, pos, &buf[..n]);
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
