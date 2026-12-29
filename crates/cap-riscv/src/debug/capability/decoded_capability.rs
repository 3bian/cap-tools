// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::capability::cheriot::Capability as CheriotCap;
use cap_common_riscv::capability::y::Capability as Y128;

use super::CapKind;
use super::push_bytes;
use super::push_hex_fixed;
use super::push_hex_u128;
use super::push_hex_u64;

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

    pub fn perms_bytes(&self) -> &[u8] {
        &self.perms[..self.perms_len]
    }
}
