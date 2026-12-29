// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::COLUMNS;
use super::DIMS;
use super::Row;
use super::add;
use super::gcd;
use super::mul;
use super::narrow;
use super::narrow8;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Lin {
    pub a: [i64; COLUMNS],
    pub c: i64,
}

impl Lin {
    pub fn add_constant(&self, k: i64) -> Option<Lin> {
        let mut out = *self;
        out.c = add(out.c, k)?;
        Some(out)
    }

    pub fn combine(&self, p: i64, other: &Lin, q: i64) -> Option<Lin> {
        let mut out = Lin::constant(0);
        let mut i = 0;
        while i < COLUMNS {
            out.a[i] = add(mul(self.a[i], p)?, mul(other.a[i], q)?)?;
            i += 1;
        }
        out.c = add(mul(self.c, p)?, mul(other.c, q)?)?;
        Some(out)
    }

    pub fn constant(c: i64) -> Lin {
        Lin { a: [0; COLUMNS], c }
    }

    pub fn dim(d: usize) -> Lin {
        let mut l = Lin::constant(0);
        if d < COLUMNS {
            l.a[d] = 1;
        }
        l
    }

    pub(super) fn eliminate(&self, d: usize, e: &Lin) -> Option<Lin> {
        if self.a[d] == 0 {
            return Some(*self);
        }
        let k = e.a[d];
        let s = self.a[d];
        let g = gcd(k, s);
        let out = self.combine(k / g, e, -(s / g))?;
        Some(out)
    }

    pub(super) fn equality(&self) -> Option<Lin> {
        let g = self.factor();
        if g == 0 {
            return Some(*self);
        }
        if self.c % g != 0 {
            return None;
        }
        let mut out = *self;
        let mut i = 0;
        while i < COLUMNS {
            out.a[i] /= g;
            i += 1;
        }
        out.c /= g;
        if let Some(p) = out.pivot()
            && out.a[p] < 0
        {
            let mut i = 0;
            while i < COLUMNS {
                out.a[i] = -out.a[i];
                i += 1;
            }
            out.c = -out.c;
        }
        Some(out)
    }

    pub(super) fn factor(&self) -> i64 {
        let mut g = 0;
        let mut i = 0;
        while i < COLUMNS {
            g = gcd(g, self.a[i]);
            i += 1;
        }
        g
    }

    pub fn is_constant(&self) -> bool {
        let mut i = 0;
        while i < COLUMNS {
            if self.a[i] != 0 {
                return false;
            }
            i += 1;
        }
        true
    }

    pub fn minus(&self, other: &Lin) -> Option<Lin> {
        self.combine(1, other, -1)
    }

    pub(super) fn of(r: &Row) -> Lin {
        let mut l = Lin::constant(r.c as i64);
        let mut i = 0;
        while i < DIMS {
            l.a[i] = r.a[i] as i64;
            i += 1;
        }
        l
    }

    pub(super) fn pivot(&self) -> Option<usize> {
        let mut i = 0;
        while i < COLUMNS {
            if self.a[i] != 0 {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn plus(&self, other: &Lin) -> Option<Lin> {
        self.combine(1, other, 1)
    }

    pub(super) fn row(&self) -> Option<Row> {
        if self.a[DIMS] != 0 {
            return None;
        }
        let mut r = Row {
            a: [0; DIMS],
            c: narrow(self.c)?,
        };
        let mut i = 0;
        while i < DIMS {
            r.a[i] = narrow8(self.a[i])?;
            i += 1;
        }
        Some(r)
    }

    pub fn scale(&self, k: i64) -> Option<Lin> {
        self.combine(k, &Lin::constant(0), 0)
    }

    pub(super) fn tightened(&self) -> Lin {
        let g = self.factor();
        if g <= 1 {
            return *self;
        }
        let mut out = *self;
        let mut i = 0;
        while i < COLUMNS {
            out.a[i] /= g;
            i += 1;
        }
        out.c = self.c.div_euclid(g);
        out
    }
}
