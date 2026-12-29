// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::tables::bits::Bits;
use crate::tables::operand::Operand;
use crate::tables::set::Set;

use super::order::whole;

pub fn fields(set: &Set, r: usize, w: usize) -> Bits {
    let row = &set.rows[r];
    let mut bits = Bits::new();
    let mut i = 0;
    while i < row.operand_count {
        let o = row.operands[i] as usize;
        if whole(set, o) == w {
            let b = set.operands[o].bits;
            let mut f = 0;
            while f < b.count {
                bits.add(b.fields[f]);
                f += 1;
            }
        }
        i += 1;
    }
    bits
}

pub fn fits(op: &Operand, bits: &Bits, v: i64) -> bool {
    let placed = bits.set(0, v as u64);
    if read(op, bits, placed) != v {
        return false;
    }
    if op.value_count > 0 || op.range.is_some() {
        return op.allows(v);
    }
    let mut i = 0;
    while i < op.not_count {
        if op.nots[i] == v {
            return false;
        }
        i += 1;
    }
    true
}

pub fn read(op: &Operand, bits: &Bits, word: u32) -> i64 {
    let raw = bits.get(word);
    let mask = value_mask(bits);
    if op.signed && mask != 0 {
        let top = 63 - mask.leading_zeros();
        if raw & (1u64 << top) != 0 {
            let fill = if top >= 63 {
                0
            } else {
                u64::MAX.wrapping_shl(top + 1)
            };
            return (raw | fill) as i64;
        }
    }
    raw as i64
}

pub fn register_field(op: &Operand, reg: u8) -> Option<u64> {
    let v = reg as i64;
    if !op.allows(v) {
        return None;
    }
    let (kind, start, step) = mapping(op);
    match kind {
        1 => Some(((v - start) / step) as u64),
        2 => {
            let mut i = 0;
            while i < op.value_count {
                if op.values[i] == v {
                    return Some(i as u64);
                }
                i += 1;
            }
            None
        }
        _ => Some(v as u64),
    }
}

pub fn register_of(op: &Operand, field: u64) -> u8 {
    let (kind, start, step) = mapping(op);
    match kind {
        1 => (start + field as i64 * step) as u8,
        2 => {
            if (field as usize) < op.value_count {
                op.values[field as usize] as u8
            } else {
                0
            }
        }
        _ => field as u8,
    }
}

pub fn value_mask(bits: &Bits) -> u64 {
    let mut m = 0u64;
    let mut i = 0;
    while i < bits.count {
        let f = bits.fields[i];
        let width = (f.vhi - f.vlo + 1) as u32;
        let ones = if width >= 64 {
            u64::MAX
        } else {
            (1u64 << width) - 1
        };
        m |= ones << f.vlo;
        i += 1;
    }
    m
}

fn mapping(op: &Operand) -> (u8, i64, i64) {
    if op.value_count > 1 {
        let step = op.values[1] - op.values[0];
        let mut linear = step > 0;
        let mut i = 2;
        while i < op.value_count {
            if op.values[i] - op.values[i - 1] != step {
                linear = false;
            }
            i += 1;
        }
        if !linear {
            return (2, 0, 1);
        }
        let start = if op.values[0] >= 8 { 8 } else { 0 };
        return (1, start, step);
    }
    if let Some((lo, _)) = op.range
        && lo == 8
    {
        return (1, 8, 1);
    }
    (0, 0, 1)
}
