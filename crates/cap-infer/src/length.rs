// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod known;

pub use crate::length::known::Known;
use crate::reason::Reason;

pub const FACTS: usize = 16;
pub const NONE: u8 = 0xFF;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Length {
    pub known: bool,
    pub reason: u8,
    pub base: u8,
    pub minus: u8,
    pub constant: i64,
}

impl Length {
    pub fn add(self, other: Length) -> Length {
        if !self.known {
            return self;
        }
        if !other.known {
            return other;
        }
        if other.is_constant() {
            return self.plus(other.constant);
        }
        if self.is_constant() {
            return other.plus(self.constant);
        }
        if self.minus != NONE && self.minus == other.base && other.minus == NONE {
            return Length::linear(self.base, NONE, self.constant).plus(other.constant);
        }
        Length::unknown(Reason::MissingBound)
    }

    pub fn at_most(&self, other: &Length) -> bool {
        self.known
            && other.known
            && self.base == other.base
            && self.minus == other.minus
            && self.constant <= other.constant
    }

    pub fn constant(c: i64) -> Length {
        Length {
            known: true,
            reason: 0,
            base: NONE,
            minus: NONE,
            constant: c,
        }
    }

    pub fn is_constant(&self) -> bool {
        self.known && self.base == NONE && self.minus == NONE
    }

    pub fn is_constant_of(&self, c: i64) -> bool {
        self.is_constant() && self.constant == c
    }

    pub fn join(self, other: Length) -> Length {
        if self == other {
            return self;
        }
        if !self.known {
            return self;
        }
        if !other.known {
            return other;
        }
        Length::unknown(Reason::MissingBound)
    }

    pub fn key(k: u8) -> Length {
        Length {
            known: true,
            reason: 0,
            base: k,
            minus: NONE,
            constant: 0,
        }
    }

    pub fn linear(base: u8, minus: u8, constant: i64) -> Length {
        Length {
            known: true,
            reason: 0,
            base,
            minus,
            constant,
        }
    }

    pub fn mentions(&self, k: u8) -> bool {
        self.known && (self.base == k || self.minus == k)
    }

    pub fn plus(self, c: i64) -> Length {
        if !self.known {
            return self;
        }
        match self.constant.checked_add(c) {
            Some(v) => Length::linear(self.base, self.minus, v),
            None => Length::unknown(Reason::MissingBound),
        }
    }

    pub fn sub(self, other: Length) -> Length {
        if !self.known {
            return self;
        }
        if !other.known {
            return other;
        }
        if other.is_constant() {
            return match other.constant.checked_neg() {
                Some(n) => self.plus(n),
                None => Length::unknown(Reason::MissingBound),
            };
        }
        if other.minus == NONE && other.base == self.base {
            if self.minus != NONE {
                return Length::unknown(Reason::MissingBound);
            }
            return Length::constant(self.constant).plus(-other.constant);
        }
        if other.minus == NONE && self.minus == NONE {
            return Length::linear(self.base, other.base, self.constant).plus(-other.constant);
        }
        Length::unknown(Reason::MissingBound)
    }

    pub fn unknown(reason: Reason) -> Length {
        Length {
            known: false,
            reason: reason.code(),
            base: NONE,
            minus: NONE,
            constant: 0,
        }
    }

    pub fn why(&self) -> Reason {
        match Reason::from_code(self.reason) {
            Some(r) => r,
            None => Reason::MissingBound,
        }
    }
}

fn order(ka: u8, a: &Length, kb: u8, b: &Length) -> bool {
    if ka != kb {
        return ka < kb;
    }
    if a.base != b.base {
        return a.base < b.base;
    }
    if a.minus != b.minus {
        return a.minus < b.minus;
    }
    a.constant < b.constant
}
