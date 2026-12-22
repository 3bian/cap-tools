// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::reason::Reason;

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
    pub fn constant(c: i64) -> Length {
        Length {
            known: true,
            reason: 0,
            base: NONE,
            minus: NONE,
            constant: c,
        }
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

    pub fn unknown(reason: Reason) -> Length {
        Length {
            known: false,
            reason: reason.code(),
            base: NONE,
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

    pub fn is_constant(&self) -> bool {
        self.known && self.base == NONE && self.minus == NONE
    }

    pub fn is_constant_of(&self, c: i64) -> bool {
        self.is_constant() && self.constant == c
    }

    pub fn why(&self) -> Reason {
        match Reason::from_code(self.reason) {
            Some(r) => r,
            None => Reason::MissingBound,
        }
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

    pub fn at_most(&self, other: &Length) -> bool {
        self.known
            && other.known
            && self.base == other.base
            && self.minus == other.minus
            && self.constant <= other.constant
    }

    pub fn mentions(&self, k: u8) -> bool {
        self.known && (self.base == k || self.minus == k)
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
}

pub const FACTS: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Known {
    pub upper_key: [u8; FACTS],
    pub upper: [Length; FACTS],
    pub upper_count: usize,
    pub lower_key: [u8; FACTS],
    pub lower: [i64; FACTS],
    pub lower_count: usize,
}

impl Known {
    pub fn new() -> Known {
        Known {
            upper_key: [NONE; FACTS],
            upper: [Length::constant(0); FACTS],
            upper_count: 0,
            lower_key: [NONE; FACTS],
            lower: [0; FACTS],
            lower_count: 0,
        }
    }

    pub fn below(&mut self, key: u8, bound: Length) {
        if !bound.known {
            return;
        }
        let mut i = 0;
        while i < self.upper_count {
            if self.upper_key[i] == key && self.upper[i] == bound {
                return;
            }
            i += 1;
        }
        if self.upper_count < FACTS {
            self.upper_key[self.upper_count] = key;
            self.upper[self.upper_count] = bound;
            self.upper_count += 1;
        }
    }

    pub fn at_least(&mut self, key: u8, c: i64) {
        let mut i = 0;
        while i < self.lower_count {
            if self.lower_key[i] == key {
                if c > self.lower[i] {
                    self.lower[i] = c;
                }
                return;
            }
            i += 1;
        }
        if self.lower_count < FACTS {
            self.lower_key[self.lower_count] = key;
            self.lower[self.lower_count] = c;
            self.lower_count += 1;
        }
    }

    pub fn least(&self, key: u8) -> Option<i64> {
        let mut i = 0;
        while i < self.lower_count {
            if self.lower_key[i] == key {
                return Some(self.lower[i]);
            }
            i += 1;
        }
        None
    }

    pub fn forget(&mut self, k: u8) {
        let mut i = 0;
        while i < self.upper_count {
            if self.upper_key[i] == k || self.upper[i].mentions(k) {
                self.upper_count -= 1;
                self.upper_key[i] = self.upper_key[self.upper_count];
                self.upper[i] = self.upper[self.upper_count];
            } else {
                i += 1;
            }
        }
        i = 0;
        while i < self.lower_count {
            if self.lower_key[i] == k {
                self.lower_count -= 1;
                self.lower_key[i] = self.lower_key[self.lower_count];
                self.lower[i] = self.lower[self.lower_count];
            } else {
                i += 1;
            }
        }
    }

    pub fn join(&self, other: &Known) -> Known {
        let mut k = Known::new();
        let mut i = 0;
        while i < self.upper_count {
            let mut j = 0;
            while j < other.upper_count {
                if other.upper_key[j] == self.upper_key[i] && other.upper[j] == self.upper[i] {
                    k.below(self.upper_key[i], self.upper[i]);
                }
                j += 1;
            }
            i += 1;
        }
        i = 0;
        while i < self.lower_count {
            if let Some(c) = other.least(self.lower_key[i]) {
                let m = if c < self.lower[i] { c } else { self.lower[i] };
                k.at_least(self.lower_key[i], m);
            }
            i += 1;
        }
        k.sort();
        k
    }

    pub fn sort(&mut self) {
        let mut i = 1;
        while i < self.upper_count {
            let mut j = i;
            while j > 0
                && order(
                    self.upper_key[j],
                    &self.upper[j],
                    self.upper_key[j - 1],
                    &self.upper[j - 1],
                )
            {
                self.upper_key.swap(j, j - 1);
                self.upper.swap(j, j - 1);
                j -= 1;
            }
            i += 1;
        }
        i = 1;
        while i < self.lower_count {
            let mut j = i;
            while j > 0 && self.lower_key[j] < self.lower_key[j - 1] {
                self.lower_key.swap(j, j - 1);
                self.lower.swap(j, j - 1);
                j -= 1;
            }
            i += 1;
        }
        let mut t = self.upper_count;
        while t < FACTS {
            self.upper_key[t] = NONE;
            self.upper[t] = Length::constant(0);
            t += 1;
        }
        t = self.lower_count;
        while t < FACTS {
            self.lower_key[t] = NONE;
            self.lower[t] = 0;
            t += 1;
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
