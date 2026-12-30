// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod hdr_entry;

pub use crate::eh_frame::hdr_entry::HdrEntry;
use crate::field::Field;
use crate::leb;

pub const CFA_ADVANCE_LOC: u8 = 0x40;
pub const CFA_ADVANCE_LOC1: u8 = 0x02;
pub const CFA_ADVANCE_LOC2: u8 = 0x03;
pub const CFA_ADVANCE_LOC4: u8 = 0x04;
pub const CFA_DEF_CFA: u8 = 0x0c;
pub const CFA_DEF_CFA_OFFSET: u8 = 0x0e;
pub const CFA_DEF_CFA_REGISTER: u8 = 0x0d;
pub const CFA_NOP: u8 = 0x00;
pub const CFA_OFFSET: u8 = 0x80;
pub const CFA_OFFSET_EXTENDED: u8 = 0x05;
pub const CFA_OFFSET_EXTENDED_SF: u8 = 0x11;
pub const CFA_REGISTER: u8 = 0x09;
pub const CFA_REMEMBER_STATE: u8 = 0x0a;
pub const CFA_RESTORE: u8 = 0xc0;
pub const CFA_RESTORE_EXTENDED: u8 = 0x06;
pub const CFA_RESTORE_STATE: u8 = 0x0b;
pub const CFA_SAME_VALUE: u8 = 0x08;
pub const CFA_UNDEFINED: u8 = 0x07;
pub const PE_ABS_PTR: u8 = 0x00;
pub const PE_DATAREL: u8 = 0x30;
pub const PE_DATAREL_SDATA4: u8 = PE_DATAREL | PE_SDATA4;
pub const PE_OMIT: u8 = 0xff;
pub const PE_PCREL: u8 = 0x10;
pub const PE_PCREL_SDATA4: u8 = PE_PCREL | PE_SDATA4;
pub const PE_SDATA4: u8 = 0x0b;
pub const PE_UDATA4: u8 = 0x03;

pub fn encode_advance(delta: u64, out: &mut [u8]) -> usize {
    if delta == 0 || out.len() < 5 {
        return 0;
    }
    if delta < 64 {
        out[0] = CFA_ADVANCE_LOC | (delta as u8);
        1
    } else if delta <= 0xff {
        out[0] = CFA_ADVANCE_LOC1;
        out[1] = delta as u8;
        2
    } else if delta <= 0xffff {
        out[0] = CFA_ADVANCE_LOC2;
        out[1] = (delta & 0xff) as u8;
        out[2] = ((delta >> 8) & 0xff) as u8;
        3
    } else {
        out[0] = CFA_ADVANCE_LOC4;
        Field::put32(out, 1, delta as u32);
        5
    }
}

pub fn encode_def_cfa(reg: u64, offset: u64, out: &mut [u8]) -> usize {
    if out.len() < 1 + 2 * leb::MOST {
        return 0;
    }
    out[0] = CFA_DEF_CFA;
    let n1 = put_uleb(reg, &mut out[1..]);
    let n2 = put_uleb(offset, &mut out[1 + n1..]);
    1 + n1 + n2
}

pub fn encode_def_cfa_offset(offset: u64, out: &mut [u8]) -> usize {
    if out.len() < 1 + leb::MOST {
        return 0;
    }
    out[0] = CFA_DEF_CFA_OFFSET;
    1 + put_uleb(offset, &mut out[1..])
}

pub fn encode_def_cfa_register(reg: u64, out: &mut [u8]) -> usize {
    if out.len() < 1 + leb::MOST {
        return 0;
    }
    out[0] = CFA_DEF_CFA_REGISTER;
    1 + put_uleb(reg, &mut out[1..])
}

pub fn encode_offset(reg: u64, factored: u64, out: &mut [u8]) -> usize {
    if out.len() < 1 + 2 * leb::MOST {
        return 0;
    }
    if reg < 64 {
        out[0] = CFA_OFFSET | (reg as u8);
        1 + put_uleb(factored, &mut out[1..])
    } else {
        out[0] = CFA_OFFSET_EXTENDED;
        let n1 = put_uleb(reg, &mut out[1..]);
        let n2 = put_uleb(factored, &mut out[1 + n1..]);
        1 + n1 + n2
    }
}

pub fn encode_offset_sf(reg: u64, factored: i64, out: &mut [u8]) -> usize {
    if out.len() < 1 + 2 * leb::MOST {
        return 0;
    }
    out[0] = CFA_OFFSET_EXTENDED_SF;
    let n1 = put_uleb(reg, &mut out[1..]);
    let n2 = put_sleb(factored, &mut out[1 + n1..]);
    1 + n1 + n2
}

pub fn encode_register(reg: u64, target: u64, out: &mut [u8]) -> usize {
    if out.len() < 1 + 2 * leb::MOST {
        return 0;
    }
    out[0] = CFA_REGISTER;
    let n1 = put_uleb(reg, &mut out[1..]);
    let n2 = put_uleb(target, &mut out[1 + n1..]);
    1 + n1 + n2
}

pub fn encode_restore(reg: u64, out: &mut [u8]) -> usize {
    if out.len() < 1 + leb::MOST {
        return 0;
    }
    if reg < 64 {
        out[0] = CFA_RESTORE | (reg as u8);
        1
    } else {
        out[0] = CFA_RESTORE_EXTENDED;
        1 + put_uleb(reg, &mut out[1..])
    }
}

pub fn encode_same_value(reg: u64, out: &mut [u8]) -> usize {
    if out.len() < 1 + leb::MOST {
        return 0;
    }
    out[0] = CFA_SAME_VALUE;
    1 + put_uleb(reg, &mut out[1..])
}

pub fn encode_undefined(reg: u64, out: &mut [u8]) -> usize {
    if out.len() < 1 + leb::MOST {
        return 0;
    }
    out[0] = CFA_UNDEFINED;
    1 + put_uleb(reg, &mut out[1..])
}

pub fn scan_fdes(eh_frame: &[u8], eh_frame_vaddr: u64, out: &mut [HdrEntry]) -> usize {
    let mut count = 0usize;
    let mut pos = 0usize;
    while pos + 8 <= eh_frame.len() {
        let len = Field::get32(eh_frame, pos) as usize;
        if len == 0 {
            break;
        }
        let next = pos + 4 + len;
        if next > eh_frame.len() {
            break;
        }
        let cie_ptr = Field::get32(eh_frame, pos + 4);
        if cie_ptr != 0 && pos + 12 <= next && count < out.len() {
            let pc_rel = Field::get32(eh_frame, pos + 8) as i32 as i64;
            let pc_loc = (eh_frame_vaddr + pos as u64 + 8).wrapping_add(pc_rel as u64);
            out[count] = HdrEntry {
                initial_loc: pc_loc,
                fde_address: eh_frame_vaddr + pos as u64,
            };
            count += 1;
        }
        pos = next;
    }
    let mut i = 1;
    while i < count {
        let key = out[i];
        let mut j = i;
        while j > 0 && out[j - 1].initial_loc > key.initial_loc {
            out[j] = out[j - 1];
            j -= 1;
        }
        out[j] = key;
        i += 1;
    }
    count
}

pub fn write_cie(
    bits: u32,
    has_personality: bool,
    has_lsda: bool,
    personality_off: &mut Option<usize>,
    out: &mut [u8],
) -> usize {
    let align = if bits == 64 { 8usize } else { 4usize };
    let data_align: i64 = if bits == 64 { -8 } else { -4 };
    let mut n = 4usize;
    if out.len() < 64 {
        return 0;
    }
    Field::put32(out, n, 0);
    n += 4;
    out[n] = 1;
    n += 1;
    out[n] = b'z';
    n += 1;
    if has_personality {
        out[n] = b'P';
        n += 1;
    }
    if has_lsda {
        out[n] = b'L';
        n += 1;
    }
    out[n] = b'R';
    n += 1;
    out[n] = 0;
    n += 1;
    n += put_uleb(1, &mut out[n..]);
    n += put_sleb(data_align, &mut out[n..]);
    n += put_uleb(1, &mut out[n..]);
    let aug_len: u64 = (if has_personality { 5 } else { 0 }) + (if has_lsda { 1 } else { 0 }) + 1;
    n += put_uleb(aug_len, &mut out[n..]);
    if has_personality {
        out[n] = PE_PCREL_SDATA4;
        n += 1;
        *personality_off = Some(n);
        Field::put32(out, n, 0);
        n += 4;
    } else {
        *personality_off = None;
    }
    if has_lsda {
        out[n] = PE_PCREL_SDATA4;
        n += 1;
    }
    out[n] = PE_PCREL_SDATA4;
    n += 1;
    n += encode_def_cfa(2, 0, &mut out[n..]);
    while !n.is_multiple_of(align) && n < out.len() {
        out[n] = CFA_NOP;
        n += 1;
    }
    Field::put32(out, 0, (n - 4) as u32);
    n
}

pub fn write_eh_frame_hdr(
    hdr_vaddr: u64,
    eh_frame_vaddr: u64,
    entries: &[HdrEntry],
    out: &mut [u8],
) -> usize {
    let total = 12 + entries.len() * 8;
    if out.len() < total {
        return 0;
    }
    out[0] = 1;
    out[1] = PE_PCREL_SDATA4;
    out[2] = PE_UDATA4;
    out[3] = PE_DATAREL_SDATA4;
    let eh_ptr_rel = eh_frame_vaddr.wrapping_sub(hdr_vaddr + 4) as i64 as i32;
    Field::put32(out, 4, eh_ptr_rel as u32);
    Field::put32(out, 8, entries.len() as u32);
    let mut i = 0;
    while i < entries.len() {
        let loc_rel = entries[i].initial_loc.wrapping_sub(hdr_vaddr) as i64 as i32;
        let fde_rel = entries[i].fde_address.wrapping_sub(hdr_vaddr) as i64 as i32;
        Field::put32(out, 12 + i * 8, loc_rel as u32);
        Field::put32(out, 16 + i * 8, fde_rel as u32);
        i += 1;
    }
    total
}

fn put_sleb(value: i64, out: &mut [u8]) -> usize {
    let mut buf = [0u8; leb::MOST];
    let n = leb::write_signed(value, &mut buf);
    if n > out.len() {
        return 0;
    }
    out[..n].copy_from_slice(&buf[..n]);
    n
}

fn put_uleb(value: u64, out: &mut [u8]) -> usize {
    let mut buf = [0u8; leb::MOST];
    let n = leb::write_unsigned(value, &mut buf);
    if n > out.len() {
        return 0;
    }
    out[..n].copy_from_slice(&buf[..n]);
    n
}
