// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod class;

pub use crate::tables::operand::class::Class;

use super::bits::Bits;
use super::name::Name;

pub const NOTS: usize = 8;
pub const VALUES: usize = 32;

#[derive(Clone, Copy)]
pub struct Operand {
    pub name: Name,
    pub class: Class,
    pub bits: Bits,
    pub width: u32,
    pub signed: bool,
    pub scale: u32,
    pub nots: [i64; NOTS],
    pub not_count: usize,
    pub range: Option<(i64, i64)>,
    pub values: [i64; VALUES],
    pub value_count: usize,
    pub part_of: Name,
}

impl Operand {
    pub fn allows(&self, v: i64) -> bool {
        if self.value_count > 0 {
            let mut i = 0;
            while i < self.value_count {
                if self.values[i] == v {
                    return true;
                }
                i += 1;
            }
            return false;
        }
        let (lo, hi) = self.limits();
        if v < lo || v > hi || v % self.scale as i64 != 0 {
            return false;
        }
        let mut i = 0;
        while i < self.not_count {
            if self.nots[i] == v {
                return false;
            }
            i += 1;
        }
        true
    }

    pub const fn empty() -> Operand {
        Operand {
            name: Name::empty(),
            class: Class::Immediate,
            bits: Bits::new(),
            width: 0,
            signed: false,
            scale: 1,
            nots: [0; NOTS],
            not_count: 0,
            range: None,
            values: [0; VALUES],
            value_count: 0,
            part_of: Name::empty(),
        }
    }

    pub fn limits(&self) -> (i64, i64) {
        if let Some(r) = self.range {
            return r;
        }
        let w = if self.width > 62 { 62 } else { self.width };
        let scale = self.scale as i64;
        if w == 0 {
            return (0, 0);
        }
        if self.signed {
            (-(1i64 << (w - 1)) * scale, ((1i64 << (w - 1)) - 1) * scale)
        } else {
            (0, ((1i64 << w) - 1) * scale)
        }
    }
}

fn starts(text: &[u8], prefix: &[u8]) -> bool {
    text.len() >= prefix.len()
        && &text[..prefix.len()] == prefix
        && (text.len() == prefix.len() || text[prefix.len()] == b'_')
}
