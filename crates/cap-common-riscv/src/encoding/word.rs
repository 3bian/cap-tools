// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::order::{Order, SLOTS, SP, of};
use super::values::{fields, fits, read, register_field, register_of};
use crate::tables::operand::Class;
use crate::tables::set::Set;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Register(usize),
    Range(usize),
    Same(u16, u16),
}

#[derive(Clone, Copy)]
pub struct Decoded {
    pub row: usize,
    pub order: Order,
    pub values: [i64; SLOTS],
}

pub fn values_of(set: &Set, r: usize, order: &Order, word: u32) -> [i64; SLOTS] {
    let mut v = [0i64; SLOTS];
    let mut k = 0;
    while k < order.count {
        let slot = order.slots[k];
        if slot.operand == SP {
            v[k] = 2;
        } else {
            let w = slot.operand as usize;
            let op = &set.operands[w];
            let bits = fields(set, r, w);
            v[k] = if op.class.register() && op.class != Class::Special {
                register_of(op, bits.get(word)) as i64
            } else {
                read(op, &bits, word)
            };
        }
        k += 1;
    }
    v
}

pub fn place(set: &Set, r: usize, order: &Order, values: &[i64; SLOTS]) -> Result<u32, Refusal> {
    let row = &set.rows[r];
    let mut word = row.matched;
    let mut k = 0;
    while k < order.count {
        let slot = order.slots[k];
        if slot.operand != SP {
            let w = slot.operand as usize;
            let op = &set.operands[w];
            let bits = fields(set, r, w);
            let v = values[k];
            if op.class.register() && op.class != Class::Special {
                match register_field(op, v as u8) {
                    Some(f) if v >= 0 && v < 32 => word = bits.set(word, f),
                    _ => return Err(Refusal::Register(k)),
                }
            } else {
                if !fits(op, &bits, v) {
                    return Err(Refusal::Range(k));
                }
                word = bits.set(word, v as u64);
            }
        }
        k += 1;
    }
    let mut i = 0;
    while i < row.same_count {
        let (a, b) = row.same[i];
        let mut va = None;
        let mut vb = None;
        let mut j = 0;
        while j < order.count {
            if order.slots[j].operand == a {
                va = Some(values[j]);
            }
            if order.slots[j].operand == b {
                vb = Some(values[j]);
            }
            j += 1;
        }
        if let (Some(x), Some(y)) = (va, vb)
            && x != y
        {
            return Err(Refusal::Same(a, b));
        }
        let fill = match (va, vb) {
            (Some(x), None) => Some((b, x)),
            (None, Some(y)) => Some((a, y)),
            _ => None,
        };
        if let Some((missing, v)) = fill {
            let op = &set.operands[missing as usize];
            let f = if op.class.register() && op.class != Class::Special {
                register_field(op, v as u8)
            } else {
                Some(v as u64)
            };
            if let Some(f) = f {
                word = op.bits.set(word, f);
            }
        }
        i += 1;
    }
    let mask = if row.wide { u32::MAX } else { 0xffff };
    Ok(word & mask)
}

pub fn encode(set: &Set, r: usize, values: &[i64; SLOTS]) -> Result<u32, Refusal> {
    let order = of(set, r);
    place(set, r, &order, values)
}

pub fn decode(set: &Set, word: u32) -> Option<Decoded> {
    let wide = word & 3 == 3;
    let bits = if wide { word } else { word & 0xffff };
    let r = set.decode(bits, wide)?;
    let order = of(set, r);
    Some(Decoded {
        row: r,
        order,
        values: values_of(set, r, &order, bits),
    })
}
