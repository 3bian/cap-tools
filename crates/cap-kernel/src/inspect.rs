// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Standalone theorem-statement inspection, transitive dependency closure,
//! axiom enumeration, and pure Base Rust FIPS-180-4 SHA-256 hashing (`KRN-006`).

use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::decimal;

use crate::check::{Reject, read_token};
use crate::expr::{MAX_NAME, skip_sexpr, skip_ws};

const MAX_ITEMS: usize = 64;
const MAX_DEPS: usize = 16;
const MAX_AXIOMS: usize = 16;

const SHA256_K: [u32; 64] = [
    0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5, 0x3956_c25b, 0x59f1_11f1, 0x923f_82a4,
    0xab1c_5ed5, 0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3, 0x72be_5d74, 0x80de_b1fe,
    0x9bdc_06a7, 0xc19b_f174, 0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc, 0x2de9_2c6f,
    0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da, 0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7,
    0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967, 0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc,
    0x5338_0d13, 0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85, 0xa2bf_e8a1, 0xa81a_664b,
    0xc24b_8b70, 0xc76c_51a3, 0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070, 0x19a4_c116,
    0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5, 0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
    0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208, 0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7,
    0xc671_78f2,
];

fn rotr32(x: u32, n: u32) -> u32 {
    x.rotate_right(n)
}

fn read_be32(b: &[u8]) -> u32 {
    ((b[0] as u32) << 24) | ((b[1] as u32) << 16) | ((b[2] as u32) << 8) | (b[3] as u32)
}

fn sha256_compress(state: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0u32; 64];
    let mut i = 0usize;
    while i < 16 {
        w[i] = read_be32(&block[i * 4..i * 4 + 4]);
        i += 1;
    }
    while i < 64 {
        let s0 = rotr32(w[i - 15], 7) ^ rotr32(w[i - 15], 18) ^ (w[i - 15] >> 3);
        let s1 = rotr32(w[i - 2], 17) ^ rotr32(w[i - 2], 19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
        i += 1;
    }
    let mut a = state[0];
    let mut b = state[1];
    let mut c = state[2];
    let mut d = state[3];
    let mut e = state[4];
    let mut f = state[5];
    let mut g = state[6];
    let mut h = state[7];
    let mut r = 0usize;
    while r < 64 {
        let s1 = rotr32(e, 6) ^ rotr32(e, 11) ^ rotr32(e, 25);
        let ch = (e & f) ^ ((!e) & g);
        let t1 = h
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA256_K[r])
            .wrapping_add(w[r]);
        let s0 = rotr32(a, 2) ^ rotr32(a, 13) ^ rotr32(a, 22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let t2 = s0.wrapping_add(maj);
        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(t1);
        d = c;
        c = b;
        b = a;
        a = t1.wrapping_add(t2);
        r += 1;
    }
    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
    state[4] = state[4].wrapping_add(e);
    state[5] = state[5].wrapping_add(f);
    state[6] = state[6].wrapping_add(g);
    state[7] = state[7].wrapping_add(h);
}

/// Pure Base Rust FIPS-180-4 SHA-256 digest (zero external dependencies).
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut state: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
    let mut offset = 0usize;
    let mut block = [0u8; 64];
    while offset + 64 <= data.len() {
        block.copy_from_slice(&data[offset..offset + 64]);
        sha256_compress(&mut state, &block);
        offset += 64;
    }
    let rem = data.len() - offset;
    let mut i = 0usize;
    while i < 64 {
        block[i] = 0;
        i += 1;
    }
    if rem > 0 {
        block[..rem].copy_from_slice(&data[offset..]);
    }
    block[rem] = 0x80;
    if rem >= 56 {
        sha256_compress(&mut state, &block);
        let mut j = 0usize;
        while j < 64 {
            block[j] = 0;
            j += 1;
        }
    }
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut k = 0usize;
    while k < 8 {
        block[56 + k] = ((bit_len >> (56 - k * 8)) & 0xff) as u8;
        k += 1;
    }
    sha256_compress(&mut state, &block);

    let mut out = [0u8; 32];
    let mut w = 0usize;
    while w < 8 {
        out[w * 4] = ((state[w] >> 24) & 0xff) as u8;
        out[w * 4 + 1] = ((state[w] >> 16) & 0xff) as u8;
        out[w * 4 + 2] = ((state[w] >> 8) & 0xff) as u8;
        out[w * 4 + 3] = (state[w] & 0xff) as u8;
        w += 1;
    }
    out
}

/// Format a 32-byte SHA-256 digest as 64 lowercase hex ASCII bytes.
pub fn sha256_hex(data: &[u8], out: &mut [u8; 64]) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = sha256(data);
    let mut i = 0usize;
    while i < 32 {
        out[i * 2] = HEX[(digest[i] >> 4) as usize];
        out[i * 2 + 1] = HEX[(digest[i] & 0x0f) as usize];
        i += 1;
    }
}

#[derive(Clone, Copy)]
struct SymBuf {
    bytes: [u8; MAX_NAME],
    len: usize,
}

impl SymBuf {
    fn empty() -> SymBuf {
        SymBuf {
            bytes: [0u8; MAX_NAME],
            len: 0,
        }
    }

    fn from_slice(s: &[u8]) -> SymBuf {
        let mut out = SymBuf::empty();
        let n = if s.len() > MAX_NAME { MAX_NAME } else { s.len() };
        out.bytes[..n].copy_from_slice(&s[..n]);
        out.len = n;
        out
    }

    fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

#[derive(Clone, Copy)]
struct CertItem {
    name: SymBuf,
    kind: SymBuf,
    form_start: usize,
    form_end: usize,
    stmt_start: usize,
    stmt_end: usize,
    hyps_start: usize,
    hyps_end: usize,
    deps: [SymBuf; MAX_DEPS],
    dep_count: usize,
    axioms: [SymBuf; MAX_AXIOMS],
    axiom_count: usize,
    hash_hex: [u8; 64],
}

impl CertItem {
    fn empty() -> CertItem {
        CertItem {
            name: SymBuf::empty(),
            kind: SymBuf::empty(),
            form_start: 0,
            form_end: 0,
            stmt_start: 0,
            stmt_end: 0,
            hyps_start: 0,
            hyps_end: 0,
            deps: [SymBuf::empty(); MAX_DEPS],
            dep_count: 0,
            axioms: [SymBuf::empty(); MAX_AXIOMS],
            axiom_count: 0,
            hash_hex: [b'0'; 64],
        }
    }

    fn add_dep(&mut self, name: &[u8]) {
        if name.is_empty() || self.dep_count >= MAX_DEPS {
            return;
        }
        let mut i = 0;
        while i < self.dep_count {
            if self.deps[i].slice() == name {
                return;
            }
            i += 1;
        }
        self.deps[self.dep_count] = SymBuf::from_slice(name);
        self.dep_count += 1;
    }

    fn add_axiom(&mut self, name: &[u8]) {
        if name.is_empty() || self.axiom_count >= MAX_AXIOMS {
            return;
        }
        let mut i = 0;
        while i < self.axiom_count {
            if self.axioms[i].slice() == name {
                return;
            }
            i += 1;
        }
        self.axioms[self.axiom_count] = SymBuf::from_slice(name);
        self.axiom_count += 1;
    }
}

fn scan_axioms_in_slice(slice: &[u8], item: &mut CertItem) {
    let mut pos = 0usize;
    while pos < slice.len() {
        if slice[pos] == b';' {
            while pos < slice.len() && slice[pos] != b'\n' {
                pos += 1;
            }
            continue;
        }
        if slice[pos] == b'"' {
            pos += 1;
            while pos < slice.len() {
                if slice[pos] == b'\\' && pos + 1 < slice.len() {
                    pos += 2;
                } else if slice[pos] == b'"' {
                    pos += 1;
                    break;
                } else {
                    pos += 1;
                }
            }
            continue;
        }
        if slice[pos] == b'(' {
            let mut p = pos + 1;
            if let Some(tok) = read_token(slice, &mut p)
                && tok == b"axiom"
                && let Some(ax_name) = read_token(slice, &mut p)
            {
                item.add_axiom(ax_name);
            }
        }
        pos += 1;
    }
}

fn parse_script_items(src: &[u8], out: &mut [CertItem; MAX_ITEMS]) -> Result<usize, Reject> {
    let mut count = 0usize;
    let mut pos = 0usize;
    loop {
        skip_ws(src, &mut pos);
        if pos >= src.len() {
            break;
        }
        let form_start = pos;
        if src[pos] != b'(' {
            return Err(Reject::Syntax);
        }
        let mut scan_end = pos;
        skip_sexpr(src, &mut scan_end).ok_or(Reject::Syntax)?;
        let form_end = scan_end;

        pos += 1;
        let head = read_token(src, &mut pos).ok_or(Reject::Syntax)?;
        if head == b"depends" {
            let sym = read_token(src, &mut pos).ok_or(Reject::Syntax)?;
            skip_ws(src, &mut pos);
            if pos < form_end && src[pos] == b'[' {
                pos += 1;
                let mut target_idx: Option<usize> = None;
                let mut k = 0;
                while k < count {
                    if out[k].name.slice() == sym {
                        target_idx = Some(k);
                        break;
                    }
                    k += 1;
                }
                while pos < form_end {
                    skip_ws(src, &mut pos);
                    if pos >= form_end || src[pos] == b']' {
                        break;
                    }
                    if let Some(dep) = read_token(src, &mut pos)
                        && let Some(ti) = target_idx
                    {
                        out[ti].add_dep(dep);
                    }
                }
            }
            pos = form_end;
            continue;
        }

        if count >= MAX_ITEMS {
            return Err(Reject::CapacityExceeded);
        }
        let mut item = CertItem::empty();
        item.kind = SymBuf::from_slice(head);
        item.form_start = form_start;
        item.form_end = form_end;
        sha256_hex(&src[form_start..form_end], &mut item.hash_hex);
        scan_axioms_in_slice(&src[form_start..form_end], &mut item);

        if head == b"theorem" {
            let name = read_token(src, &mut pos).ok_or(Reject::Syntax)?;
            item.name = SymBuf::from_slice(name);
            while pos < form_end {
                skip_ws(src, &mut pos);
                if pos >= form_end || src[pos] == b')' {
                    break;
                }
                let key = match read_token(src, &mut pos) {
                    Some(k) => k,
                    None => break,
                };
                skip_ws(src, &mut pos);
                let vstart = pos;
                if skip_sexpr(src, &mut pos).is_none() {
                    break;
                }
                let vend = pos;
                if key == b":hyps" {
                    item.hyps_start = vstart;
                    item.hyps_end = vend;
                } else if key == b":goal" {
                    item.stmt_start = vstart;
                    item.stmt_end = vend;
                } else if key == b":deps" {
                    let mut dp = vstart;
                    if dp < vend && src[dp] == b'[' {
                        dp += 1;
                        while dp < vend {
                            skip_ws(src, &mut dp);
                            if dp >= vend || src[dp] == b']' {
                                break;
                            }
                            if let Some(d) = read_token(src, &mut dp) {
                                item.add_dep(d);
                            } else {
                                break;
                            }
                        }
                    }
                }
            }
        } else if head == b"rv64-refines" || head == b"rv64-equiv" || head == b"asm-refines" {
            while pos < form_end {
                skip_ws(src, &mut pos);
                if pos >= form_end || src[pos] == b')' {
                    break;
                }
                let key = match read_token(src, &mut pos) {
                    Some(k) => k,
                    None => break,
                };
                skip_ws(src, &mut pos);
                let vstart = pos;
                if skip_sexpr(src, &mut pos).is_none() {
                    break;
                }
                let vend = pos;
                if key == b":symbol" {
                    item.name = SymBuf::from_slice(&src[vstart..vend]);
                } else if key == b":pre" {
                    item.hyps_start = vstart;
                    item.hyps_end = vend;
                } else if key == b":spec" {
                    item.stmt_start = vstart;
                    item.stmt_end = vend;
                } else if key == b":deps" {
                    let mut dp = vstart;
                    if dp < vend && src[dp] == b'[' {
                        dp += 1;
                        while dp < vend {
                            skip_ws(src, &mut dp);
                            if dp >= vend || src[dp] == b']' {
                                break;
                            }
                            if let Some(d) = read_token(src, &mut dp) {
                                item.add_dep(d);
                            } else {
                                break;
                            }
                        }
                    }
                }
            }
        }
        out[count] = item;
        count += 1;
        pos = form_end;
    }
    Ok(count)
}

fn find_item(items: &[CertItem], count: usize, name: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < count {
        if items[i].name.slice() == name {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn write_escaped(system: &mut System, s: &[u8]) {
    let _ = system.write(File::OUTPUT, b"\"");
    let mut i = 0;
    while i < s.len() {
        let b = s[i];
        if b == b'"' || b == b'\\' {
            let _ = system.write(File::OUTPUT, b"\\");
            let _ = system.write(File::OUTPUT, &s[i..i + 1]);
        } else if b == b'\n' || b == b'\r' || b == b'\t' {
            let _ = system.write(File::OUTPUT, b" ");
        } else {
            let _ = system.write(File::OUTPUT, &s[i..i + 1]);
        }
        i += 1;
    }
    let _ = system.write(File::OUTPUT, b"\"");
}

/// Emit standalone read-only `--show <symbol>` inspection report (`KRN-006`).
pub fn show_symbol(
    system: &mut System,
    src: &[u8],
    symbol: &[u8],
    show_hashes: bool,
) -> Result<(), Reject> {
    let mut items = [CertItem::empty(); MAX_ITEMS];
    let count = parse_script_items(src, &mut items)?;
    let root_idx = match find_item(&items, count, symbol) {
        Some(idx) => idx,
        None => return Err(Reject::BadGoal),
    };

    // Transitive BFS over declared dependencies within this script.
    let mut visited = [false; MAX_ITEMS];
    let mut queue = [0usize; MAX_ITEMS];
    let mut qhead = 0usize;
    let mut qtail = 0usize;
    visited[root_idx] = true;
    queue[qtail] = root_idx;
    qtail += 1;

    let mut ext_deps = [SymBuf::empty(); MAX_DEPS];
    let mut ext_dep_count = 0usize;
    let mut all_axioms = [SymBuf::empty(); MAX_AXIOMS * 2];
    let mut all_axiom_count = 0usize;

    while qhead < qtail {
        let cur = queue[qhead];
        qhead += 1;
        let mut a = 0;
        while a < items[cur].axiom_count {
            let ax = items[cur].axioms[a].slice();
            let mut seen = false;
            let mut j = 0;
            while j < all_axiom_count {
                if all_axioms[j].slice() == ax {
                    seen = true;
                    break;
                }
                j += 1;
            }
            if !seen && all_axiom_count < all_axioms.len() {
                all_axioms[all_axiom_count] = items[cur].axioms[a];
                all_axiom_count += 1;
            }
            a += 1;
        }
        let mut d = 0;
        while d < items[cur].dep_count {
            let dep_name = items[cur].deps[d].slice();
            if let Some(di) = find_item(&items, count, dep_name) {
                if !visited[di] && qtail < MAX_ITEMS {
                    visited[di] = true;
                    queue[qtail] = di;
                    qtail += 1;
                }
            } else if ext_dep_count < MAX_DEPS {
                let mut seen = false;
                let mut e = 0;
                while e < ext_dep_count {
                    if ext_deps[e].slice() == dep_name {
                        seen = true;
                        break;
                    }
                    e += 1;
                }
                if !seen {
                    ext_deps[ext_dep_count] = items[cur].deps[d];
                    ext_dep_count += 1;
                }
            }
            d += 1;
        }
    }

    let root = &items[root_idx];
    let _ = system.write(File::OUTPUT, b"(kernel-show {:symbol ");
    let _ = system.write(File::OUTPUT, root.name.slice());
    let _ = system.write(File::OUTPUT, b", :kind ");
    let _ = system.write(File::OUTPUT, root.kind.slice());
    if root.hyps_end > root.hyps_start {
        let _ = system.write(File::OUTPUT, b", :hyps ");
        write_escaped(system, &src[root.hyps_start..root.hyps_end]);
    }
    let _ = system.write(File::OUTPUT, b", :statement ");
    if root.stmt_end > root.stmt_start {
        write_escaped(system, &src[root.stmt_start..root.stmt_end]);
    } else {
        write_escaped(system, &src[root.form_start..root.form_end]);
    }
    if show_hashes {
        let _ = system.write(File::OUTPUT, b", :sha256 \"");
        let _ = system.write(File::OUTPUT, &root.hash_hex);
        let _ = system.write(File::OUTPUT, b"\"");
    }
    let _ = system.write(File::OUTPUT, b", :deps [");
    let mut first_dep = true;
    let mut qi = 1usize;
    while qi < qtail {
        let idx = queue[qi];
        if !first_dep {
            let _ = system.write(File::OUTPUT, b" ");
        }
        first_dep = false;
        if show_hashes {
            let _ = system.write(File::OUTPUT, b"{:symbol ");
            let _ = system.write(File::OUTPUT, items[idx].name.slice());
            let _ = system.write(File::OUTPUT, b", :sha256 \"");
            let _ = system.write(File::OUTPUT, &items[idx].hash_hex);
            let _ = system.write(File::OUTPUT, b"\"}");
        } else {
            let _ = system.write(File::OUTPUT, items[idx].name.slice());
        }
        qi += 1;
    }
    let mut ei = 0usize;
    while ei < ext_dep_count {
        if !first_dep {
            let _ = system.write(File::OUTPUT, b" ");
        }
        first_dep = false;
        let _ = system.write(File::OUTPUT, ext_deps[ei].slice());
        ei += 1;
    }
    let _ = system.write(File::OUTPUT, b"], :axioms [");
    let mut ai = 0usize;
    while ai < all_axiom_count {
        if ai > 0 {
            let _ = system.write(File::OUTPUT, b" ");
        }
        let _ = system.write(File::OUTPUT, all_axioms[ai].slice());
        ai += 1;
    }
    let mut nbuf = [0u8; 16];
    let nlen = decimal(all_axiom_count as u64, &mut nbuf);
    let _ = system.write(File::OUTPUT, b"], :axiom-count ");
    let _ = system.write(File::OUTPUT, &nbuf[..nlen]);
    let _ = system.write(File::OUTPUT, b"})\n");
    Ok(())
}

/// Emit deterministic SHA-256 content hashes for the entire script and every checked item (`--hashes`).
pub fn write_hashes(system: &mut System, src: &[u8]) -> Result<(), Reject> {
    let mut script_hex = [0u8; 64];
    sha256_hex(src, &mut script_hex);
    let mut items = [CertItem::empty(); MAX_ITEMS];
    let count = parse_script_items(src, &mut items)?;
    let _ = system.write(File::OUTPUT, b"(kernel-hashes {:script-sha256 \"");
    let _ = system.write(File::OUTPUT, &script_hex);
    let _ = system.write(File::OUTPUT, b"\", :items [");
    let mut i = 0;
    while i < count {
        if i > 0 {
            let _ = system.write(File::OUTPUT, b" ");
        }
        let _ = system.write(File::OUTPUT, b"{:symbol ");
        let _ = system.write(File::OUTPUT, items[i].name.slice());
        let _ = system.write(File::OUTPUT, b", :sha256 \"");
        let _ = system.write(File::OUTPUT, &items[i].hash_hex);
        let _ = system.write(File::OUTPUT, b"\"}");
        i += 1;
    }
    let _ = system.write(File::OUTPUT, b"]})\n");
    Ok(())
}
