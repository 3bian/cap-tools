// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::encoding::order::{self, SLOTS, of};
use crate::encoding::word::{place, values_of};
use crate::tables::name::Name;
use crate::tables::set::Set;

pub const SP: u8 = u8::MAX;
pub const N: u8 = u8::MAX - 1;
pub const PARTS: usize = 3;

#[derive(Clone, Copy)]
pub struct Compress {
    pub long: Name,
    pub short: Name,
    pub from: [u8; PARTS],
    pub equal: (u8, u8),
    pub fixed: [(u8, i64); PARTS],
}

impl Compress {
    pub const fn new(long: Name, short: Name) -> Compress {
        Compress {
            long,
            short,
            from: [N; PARTS],
            equal: (N, N),
            fixed: [(N, 0); PARTS],
        }
    }
}

pub fn is_operand(index: u8) -> bool {
    index != N && index != SP
}

pub fn usable_row(set: &Set, name: &[u8], from: usize) -> Option<usize> {
    let mut r = from;
    while r < set.row_count {
        if set.rows[r].usable && set.rows[r].name.get() == name {
            return Some(r);
        }
        r += 1;
    }
    None
}

pub fn compress(set: &Set, word: u32) -> Option<u32> {
    let r = set.decode(word, true)?;
    let long = of(set, r);
    let lv = values_of(set, r, &long, word);
    let name = set.rows[r].name.get();
    let mut e = 0;
    while let Some(c) = set.compression(e) {
        e += 1;
        if c.long.get() != name {
            continue;
        }
        let mut ok = true;
        let mut j = 0;
        while j < PARTS {
            let (at, v) = c.fixed[j];
            if is_operand(at) && ((at as usize) >= long.count || lv[at as usize] != v) {
                ok = false;
            }
            j += 1;
        }
        let (a, b) = c.equal;
        if is_operand(a) && is_operand(b) && lv[a as usize] != lv[b as usize] {
            ok = false;
        }
        if !ok {
            continue;
        }
        let mut candidate = usable_row(set, c.short.get(), 0);
        while let Some(rs) = candidate {
            let so = of(set, rs);
            let mut sv = [0i64; SLOTS];
            let mut fit = true;
            let mut k = 0;
            while k < so.count {
                if k >= PARTS {
                    fit = false;
                    break;
                }
                let from = c.from[k];
                if so.slots[k].operand == order::SP || from == SP {
                    sv[k] = 2;
                } else if is_operand(from) && (from as usize) < long.count {
                    sv[k] = lv[from as usize];
                } else {
                    fit = false;
                }
                k += 1;
            }
            if c.short.get() == b"c.lui" {
                sv[1] = sv[1].wrapping_shl(44) >> 44;
            }
            if fit && let Ok(w) = place(set, rs, &so, &sv) {
                return Some(w);
            }
            candidate = usable_row(set, c.short.get(), rs + 1);
        }
    }
    None
}

pub fn expand(set: &Set, halfword: u16) -> Option<u32> {
    let bits = u32::from(halfword);
    let r = set.decode(bits, false)?;
    let so = of(set, r);
    let sv = values_of(set, r, &so, bits);
    let name = set.rows[r].name.get();
    let mut e = 0;
    while let Some(c) = set.compression(e) {
        e += 1;
        if c.short.get() != name {
            continue;
        }
        let mut candidate = usable_row(set, c.long.get(), 0);
        while let Some(rl) = candidate {
            let lo = of(set, rl);
            let mut lv = [0i64; SLOTS];
            let mut given = [false; SLOTS];
            let mut fit = true;
            let mut k = 0;
            while k < so.count {
                let from = if k < PARTS { c.from[k] } else { N };
                if so.slots[k].operand == order::SP || from == SP {
                } else if is_operand(from) && (from as usize) < lo.count {
                    lv[from as usize] = sv[k];
                    given[from as usize] = true;
                } else {
                    fit = false;
                }
                k += 1;
            }
            let (a, b) = c.equal;
            if is_operand(a) && is_operand(b) && (a as usize) < lo.count && (b as usize) < lo.count
            {
                if given[a as usize] {
                    lv[b as usize] = lv[a as usize];
                } else if given[b as usize] {
                    lv[a as usize] = lv[b as usize];
                }
            }
            let mut j = 0;
            while j < PARTS {
                let (at, v) = c.fixed[j];
                if is_operand(at) && (at as usize) < lo.count {
                    lv[at as usize] = v;
                }
                j += 1;
            }
            if name == b"c.lui" {
                lv[1] &= 0xfffff;
            }
            if fit && let Ok(w) = place(set, rl, &lo, &lv) {
                return Some(w);
            }
            candidate = usable_row(set, c.long.get(), rl + 1);
        }
    }
    None
}
