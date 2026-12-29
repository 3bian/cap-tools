// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::FACTS;
use super::Length;
use super::NONE;
use super::order;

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
