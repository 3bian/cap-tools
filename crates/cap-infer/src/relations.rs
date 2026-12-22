// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const DIMS: usize = 10;
pub const ROWS: usize = 16;
const WORK: usize = 64;
const COLUMNS: usize = DIMS + 1;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub a: [i8; DIMS],
    pub c: i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Lin {
    pub a: [i64; COLUMNS],
    pub c: i64,
}

impl Lin {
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

    pub fn plus(&self, other: &Lin) -> Option<Lin> {
        self.combine(1, other, 1)
    }

    pub fn minus(&self, other: &Lin) -> Option<Lin> {
        self.combine(1, other, -1)
    }

    pub fn scale(&self, k: i64) -> Option<Lin> {
        self.combine(k, &Lin::constant(0), 0)
    }

    pub fn add_constant(&self, k: i64) -> Option<Lin> {
        let mut out = *self;
        out.c = add(out.c, k)?;
        Some(out)
    }

    fn of(r: &Row) -> Lin {
        let mut l = Lin::constant(r.c as i64);
        let mut i = 0;
        while i < DIMS {
            l.a[i] = r.a[i] as i64;
            i += 1;
        }
        l
    }

    fn row(&self) -> Option<Row> {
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

    fn factor(&self) -> i64 {
        let mut g = 0;
        let mut i = 0;
        while i < COLUMNS {
            g = gcd(g, self.a[i]);
            i += 1;
        }
        g
    }

    fn tightened(&self) -> Lin {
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

    fn pivot(&self) -> Option<usize> {
        let mut i = 0;
        while i < COLUMNS {
            if self.a[i] != 0 {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn equality(&self) -> Option<Lin> {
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

    fn eliminate(&self, d: usize, e: &Lin) -> Option<Lin> {
        if self.a[d] == 0 {
            return Some(*self);
        }
        let k = e.a[d];
        let s = self.a[d];
        let g = gcd(k, s);
        let out = self.combine(k / g, e, -(s / g))?;
        Some(out)
    }
}

fn mul(a: i64, b: i64) -> Option<i64> {
    a.checked_mul(b)
}

fn add(a: i64, b: i64) -> Option<i64> {
    a.checked_add(b)
}

fn narrow(v: i64) -> Option<i32> {
    if v < i32::MIN as i64 || v > i32::MAX as i64 {
        return None;
    }
    Some(v as i32)
}

fn narrow8(v: i64) -> Option<i8> {
    if v < i8::MIN as i64 || v > i8::MAX as i64 {
        return None;
    }
    Some(v as i8)
}

fn gcd(a: i64, b: i64) -> i64 {
    let mut x = a.unsigned_abs();
    let mut y = b.unsigned_abs();
    while y != 0 {
        let t = x % y;
        x = y;
        y = t;
    }
    x as i64
}

fn empty_row() -> Row {
    Row { a: [0; DIMS], c: 0 }
}

struct Work {
    rows: [Lin; WORK],
    count: usize,
    lost: bool,
}

impl Work {
    fn new() -> Work {
        Work {
            rows: [Lin::constant(0); WORK],
            count: 0,
            lost: false,
        }
    }

    fn push(&mut self, l: Lin) {
        let t = l.tightened();
        if t.is_constant() && t.c >= 0 {
            return;
        }
        let mut i = 0;
        while i < self.count {
            if self.rows[i] == t {
                return;
            }
            i += 1;
        }
        if self.count == WORK {
            self.lost = true;
            return;
        }
        self.rows[self.count] = t;
        self.count += 1;
    }

    fn contradiction(&self) -> bool {
        let mut i = 0;
        while i < self.count {
            if self.rows[i].is_constant() && self.rows[i].c < 0 {
                return true;
            }
            i += 1;
        }
        false
    }

    fn eliminate(&self, d: usize) -> Work {
        let mut out = Work::new();
        out.lost = self.lost;
        let mut i = 0;
        while i < self.count {
            if self.rows[i].a[d] == 0 {
                out.push(self.rows[i]);
            }
            i += 1;
        }
        i = 0;
        while i < self.count {
            let p = self.rows[i];
            if p.a[d] > 0 {
                let mut j = 0;
                while j < self.count {
                    let n = self.rows[j];
                    if n.a[d] < 0 {
                        let g = gcd(p.a[d], n.a[d]);
                        match p.combine(-n.a[d] / g, &n, p.a[d] / g) {
                            Some(r) => out.push(r),
                            None => out.lost = true,
                        }
                    }
                    j += 1;
                }
            }
            i += 1;
        }
        out
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Relations {
    pub eq: [Row; DIMS],
    pub eq_count: usize,
    pub ge: [Row; ROWS],
    pub ge_count: usize,
}

impl Relations {
    pub fn new() -> Relations {
        Relations {
            eq: [empty_row(); DIMS],
            eq_count: 0,
            ge: [empty_row(); ROWS],
            ge_count: 0,
        }
    }

    pub fn is_top(&self) -> bool {
        self.eq_count == 0 && self.ge_count == 0
    }

    pub fn mentions(&self, d: usize) -> bool {
        let mut i = 0;
        while i < self.eq_count {
            if self.eq[i].a[d] != 0 {
                return true;
            }
            i += 1;
        }
        i = 0;
        while i < self.ge_count {
            if self.ge[i].a[d] != 0 {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn reduce(&self, l: &Lin) -> Option<Lin> {
        let mut out = *l;
        let mut i = 0;
        while i < self.eq_count {
            let e = Lin::of(&self.eq[i]);
            if let Some(p) = e.pivot() {
                out = out.eliminate(p, &e)?;
            }
            i += 1;
        }
        Some(out)
    }

    pub fn add_eq(&mut self, l: &Lin) -> bool {
        let r = match self.reduce(l) {
            Some(r) => r,
            None => return true,
        };
        let e = match r.equality() {
            Some(e) => e,
            None => return false,
        };
        if e.pivot().is_none() {
            return e.c == 0;
        }
        if e.row().is_none() {
            return true;
        }
        let mut eqs = [Lin::constant(0); COLUMNS];
        let mut count = 0;
        let mut i = 0;
        while i < self.eq_count {
            eqs[count] = Lin::of(&self.eq[i]);
            count += 1;
            i += 1;
        }
        eqs[count] = e;
        count += 1;
        let mut done = 0;
        let mut col = 0;
        while col < DIMS && done < count {
            let mut p = done;
            while p < count && eqs[p].a[col] == 0 {
                p += 1;
            }
            if p < count {
                eqs.swap(done, p);
                let pivot = match eqs[done].equality() {
                    Some(x) => x,
                    None => return false,
                };
                eqs[done] = pivot;
                let mut k = 0;
                while k < count {
                    if k != done {
                        match eqs[k].eliminate(col, &pivot) {
                            Some(x) => match x.equality() {
                                Some(x) => eqs[k] = x,
                                None => return false,
                            },
                            None => eqs[k] = Lin::constant(0),
                        }
                    }
                    k += 1;
                }
                done += 1;
            }
            col += 1;
        }
        let mut ges = [Lin::constant(0); ROWS];
        let g = self.ge_count;
        i = 0;
        while i < g {
            ges[i] = Lin::of(&self.ge[i]);
            i += 1;
        }
        self.eq_count = 0;
        i = 0;
        while i < count {
            if eqs[i].pivot().is_none() {
                if eqs[i].c != 0 {
                    return false;
                }
            } else if let Some(row) = eqs[i].row()
                && self.eq_count < DIMS
            {
                self.eq[self.eq_count] = row;
                self.eq_count += 1;
            }
            i += 1;
        }
        self.ge_count = 0;
        let mut ok = true;
        i = 0;
        while i < g {
            ok &= self.add_ge(&ges[i]);
            i += 1;
        }
        ok
    }

    pub fn add_ge(&mut self, l: &Lin) -> bool {
        let r = match self.reduce(l) {
            Some(r) => r.tightened(),
            None => return true,
        };
        if r.is_constant() {
            return r.c >= 0;
        }
        let row = match r.row() {
            Some(row) => row,
            None => return true,
        };
        let mut i = 0;
        while i < self.ge_count {
            let o = self.ge[i];
            if o.a == row.a {
                if row.c < o.c {
                    self.ge[i].c = row.c;
                }
                return true;
            }
            let mut opposite = true;
            let mut k = 0;
            while k < DIMS {
                if o.a[k] != -row.a[k] {
                    opposite = false;
                }
                k += 1;
            }
            if opposite {
                let sum = o.c as i64 + row.c as i64;
                if sum < 0 {
                    return false;
                }
                if sum == 0 {
                    let mut rest = Relations::new();
                    rest.eq = self.eq;
                    rest.eq_count = self.eq_count;
                    let mut j = 0;
                    while j < self.ge_count {
                        if j != i {
                            rest.ge[rest.ge_count] = self.ge[j];
                            rest.ge_count += 1;
                        }
                        j += 1;
                    }
                    *self = rest;
                    return self.add_eq(&r);
                }
            }
            i += 1;
        }
        if self.ge_count == ROWS {
            return true;
        }
        let mut at = self.ge_count;
        while at > 0 && greater(&self.ge[at - 1], &row) {
            self.ge[at] = self.ge[at - 1];
            at -= 1;
        }
        self.ge[at] = row;
        self.ge_count += 1;
        true
    }

    pub fn assume_ge(&mut self, l: &Lin) -> bool {
        self.add_ge(l) && self.feasible_near(l)
    }

    pub fn assume_eq(&mut self, l: &Lin) -> bool {
        self.add_eq(l) && self.feasible_near(l)
    }

    fn feasible_near(&self, l: &Lin) -> bool {
        let mut seed = *l;
        if let Some(r) = self.reduce(l) {
            let mut i = 0;
            while i < COLUMNS {
                if r.a[i] != 0 {
                    seed.a[i] = 1;
                }
                i += 1;
            }
        }
        !infeasible(focus(&self.work(), &seed))
    }

    fn work(&self) -> Work {
        let mut w = Work::new();
        let mut i = 0;
        while i < self.ge_count {
            w.push(Lin::of(&self.ge[i]));
            i += 1;
        }
        w
    }

    pub fn feasible(&self) -> bool {
        !infeasible(self.work())
    }

    pub fn entails_ge(&self, l: &Lin, extra: &[Lin]) -> bool {
        let r = match self.reduce(l) {
            Some(r) => r,
            None => return false,
        };
        if r.is_constant() {
            return r.c >= 0;
        }
        let mut w = self.work();
        let mut i = 0;
        while i < extra.len() {
            if let Some(x) = self.reduce(&extra[i]) {
                w.push(x);
            }
            i += 1;
        }
        match negated(&r) {
            Some(n) => w.push(n),
            None => return false,
        }
        infeasible(focus(&w, &r))
    }

    pub fn entails_eq(&self, l: &Lin, extra: &[Lin]) -> bool {
        if let Some(r) = self.reduce(l)
            && r.is_constant()
        {
            return r.c == 0;
        }
        match l.scale(-1) {
            Some(n) => self.entails_ge(l, extra) && self.entails_ge(&n, extra),
            None => false,
        }
    }

    pub fn bounds(&self, l: &Lin, extra: &[Lin]) -> (Option<i64>, Option<i64>) {
        let t = match Lin::dim(DIMS).minus(l) {
            Some(t) => t,
            None => return (None, None),
        };
        let r = match self.reduce(&t) {
            Some(r) => r,
            None => return (None, None),
        };
        let mut w = self.work();
        let mut i = 0;
        while i < extra.len() {
            if let Some(x) = self.reduce(&extra[i]) {
                w.push(x);
            }
            i += 1;
        }
        match r.scale(-1) {
            Some(n) => {
                w.push(r);
                w.push(n);
            }
            None => return (None, None),
        }
        let w = eliminate_all(focus(&w, &r), DIMS);
        let mut low: Option<i64> = None;
        let mut high: Option<i64> = None;
        i = 0;
        while i < w.count {
            let x = w.rows[i];
            let k = x.a[DIMS];
            if k > 0 {
                let b = (-x.c).div_euclid(k) + if (-x.c).rem_euclid(k) != 0 { 1 } else { 0 };
                low = Some(match low {
                    Some(l) if l > b => l,
                    _ => b,
                });
            } else if k < 0 {
                let b = x.c.div_euclid(-k);
                high = Some(match high {
                    Some(h) if h < b => h,
                    _ => b,
                });
            }
            i += 1;
        }
        (low, high)
    }

    pub fn forget(&mut self, d: usize) {
        if !self.mentions(d) {
            return;
        }
        let mut eqs = [Lin::constant(0); DIMS];
        let mut count = 0;
        let mut by: Option<Lin> = None;
        let mut i = 0;
        while i < self.eq_count {
            let e = Lin::of(&self.eq[i]);
            if by.is_none() && e.a[d] != 0 {
                let mut f = e;
                if f.a[d] < 0 {
                    f = match f.scale(-1) {
                        Some(f) => f,
                        None => Lin::constant(0),
                    };
                }
                by = Some(f);
            } else {
                eqs[count] = e;
                count += 1;
            }
            i += 1;
        }
        let mut w = Work::new();
        i = 0;
        while i < self.ge_count {
            w.push(Lin::of(&self.ge[i]));
            i += 1;
        }
        if let Some(e) = by {
            let mut k = 0;
            while k < count {
                eqs[k] = match eqs[k].eliminate(d, &e) {
                    Some(x) => x,
                    None => Lin::constant(0),
                };
                k += 1;
            }
            let mut v = Work::new();
            k = 0;
            while k < w.count {
                if let Some(x) = w.rows[k].eliminate(d, &e) {
                    v.push(x);
                }
                k += 1;
            }
            w = v;
        } else {
            w = w.eliminate(d);
        }
        *self = Relations::new();
        i = 0;
        while i < count {
            self.add_eq(&eqs[i]);
            i += 1;
        }
        i = 0;
        while i < w.count {
            self.add_ge(&w.rows[i]);
            i += 1;
        }
    }

    pub fn assign(&mut self, x: usize, l: &Lin) {
        let k = l.a[x];
        if k == 0 {
            self.forget(x);
            if let Some(e) = l.minus(&Lin::dim(x)) {
                self.add_eq(&e);
            }
            return;
        }
        let mut rest = *l;
        rest.a[x] = 0;
        let s = if k > 0 { 1 } else { -1 };
        let mut eqs = [Lin::constant(0); DIMS];
        let mut ok = [false; DIMS];
        let mut i = 0;
        while i < self.eq_count {
            if let Some(r) = substitute(&Lin::of(&self.eq[i]), x, k, s, &rest) {
                eqs[i] = r;
                ok[i] = true;
            }
            i += 1;
        }
        let mut ges = [Lin::constant(0); ROWS];
        let mut gok = [false; ROWS];
        i = 0;
        while i < self.ge_count {
            if let Some(r) = substitute(&Lin::of(&self.ge[i]), x, k, s, &rest) {
                ges[i] = r;
                gok[i] = true;
            }
            i += 1;
        }
        let (ec, gc) = (self.eq_count, self.ge_count);
        *self = Relations::new();
        i = 0;
        while i < ec {
            if ok[i] {
                self.add_eq(&eqs[i]);
            }
            i += 1;
        }
        i = 0;
        while i < gc {
            if gok[i] {
                self.add_ge(&ges[i]);
            }
            i += 1;
        }
    }

    fn generators(&self, out: &mut [[i64; COLUMNS]; COLUMNS]) -> usize {
        let mut m = [[0i64; COLUMNS]; COLUMNS];
        let mut i = 0;
        while i < self.eq_count {
            let l = Lin::of(&self.eq[i]);
            let mut k = 0;
            while k < DIMS {
                m[i][k] = l.a[k];
                k += 1;
            }
            m[i][DIMS] = l.c;
            i += 1;
        }
        null_space(&m, self.eq_count, out)
    }

    pub fn join(&self, other: &Relations) -> Relations {
        if self.is_top() || other.is_top() {
            return Relations::new();
        }
        if self == other {
            return *self;
        }
        let mut out = Relations::new();
        hull(self, other, &mut out);
        keep_held(self, other, &mut out, true);
        keep_held(other, self, &mut out, true);
        join_differences(self, other, &mut out);
        out
    }

    pub fn widen(&self, newer: &Relations) -> Relations {
        if self.is_top() || newer.is_top() {
            return Relations::new();
        }
        if self == newer {
            return *self;
        }
        let mut out = Relations::new();
        hull(self, newer, &mut out);
        keep_held(self, newer, &mut out, false);
        out
    }

    fn shows(&self, l: &Lin) -> Option<bool> {
        let r = self.reduce(l)?.tightened();
        if r.is_constant() {
            return Some(r.c >= 0);
        }
        let row = r.row()?;
        let mut i = 0;
        while i < self.ge_count {
            if self.ge[i].a == row.a && self.ge[i].c <= row.c {
                return Some(true);
            }
            i += 1;
        }
        None
    }

    fn holds(&self, l: &Lin) -> bool {
        match self.shows(l) {
            Some(b) => b,
            None => self.entails_ge(l, &[]),
        }
    }
}

fn negated(r: &Lin) -> Option<Lin> {
    r.scale(-1)?.add_constant(-1)
}

fn greater(x: &Row, y: &Row) -> bool {
    let mut i = 0;
    while i < DIMS {
        if x.a[i] != y.a[i] {
            return x.a[i] > y.a[i];
        }
        i += 1;
    }
    x.c > y.c
}

fn substitute(r: &Lin, x: usize, k: i64, s: i64, rest: &Lin) -> Option<Lin> {
    let rx = r.a[x];
    let mut base = *r;
    base.a[x] = 0;
    let base = base.scale(k.abs())?;
    let mut t = rest.scale(-1)?;
    t.a[x] = 1;
    base.combine(1, &t, mul(rx, s)?)
}

fn focus(w: &Work, seed: &Lin) -> Work {
    let mut marked = [false; COLUMNS];
    let mut i = 0;
    while i < COLUMNS {
        marked[i] = seed.a[i] != 0;
        i += 1;
    }
    let mut taken = [false; WORK];
    let mut changed = true;
    while changed {
        changed = false;
        i = 0;
        while i < w.count {
            if !taken[i] {
                let mut touches = false;
                let mut d = 0;
                while d < COLUMNS {
                    if w.rows[i].a[d] != 0 && marked[d] {
                        touches = true;
                    }
                    d += 1;
                }
                if touches {
                    taken[i] = true;
                    changed = true;
                    d = 0;
                    while d < COLUMNS {
                        if w.rows[i].a[d] != 0 {
                            marked[d] = true;
                        }
                        d += 1;
                    }
                }
            }
            i += 1;
        }
    }
    let mut out = Work::new();
    out.lost = w.lost;
    i = 0;
    while i < w.count {
        if taken[i] {
            out.push(w.rows[i]);
        }
        i += 1;
    }
    out
}

fn eliminate_all(mut w: Work, keep: usize) -> Work {
    loop {
        if w.contradiction() {
            return w;
        }
        let mut best = COLUMNS;
        let mut cost = usize::MAX;
        let mut d = 0;
        while d < COLUMNS {
            if d != keep {
                let (mut pos, mut neg) = (0, 0);
                let mut i = 0;
                while i < w.count {
                    if w.rows[i].a[d] > 0 {
                        pos += 1;
                    } else if w.rows[i].a[d] < 0 {
                        neg += 1;
                    }
                    i += 1;
                }
                if pos + neg > 0 && pos * neg < cost {
                    cost = pos * neg;
                    best = d;
                }
            }
            d += 1;
        }
        if best == COLUMNS {
            return w;
        }
        w = w.eliminate(best);
    }
}

fn infeasible(w: Work) -> bool {
    eliminate_all(w, COLUMNS).contradiction()
}

fn keep_held(from: &Relations, other: &Relations, out: &mut Relations, bounds: bool) {
    let mut candidates = [Lin::constant(0); ROWS + 2 * DIMS + 2 * DIMS];
    let mut n = 0;
    add_candidates(from, &mut candidates, &mut n, bounds);
    let mut i = 0;
    while i < n {
        let c = candidates[i];
        if out.shows(&c) != Some(true) && other.holds(&c) {
            out.add_ge(&c);
        }
        i += 1;
    }
}

fn add_candidates(r: &Relations, out: &mut [Lin], n: &mut usize, bounds: bool) {
    let mut i = 0;
    while i < r.ge_count && *n < out.len() {
        out[*n] = Lin::of(&r.ge[i]);
        *n += 1;
        i += 1;
    }
    i = 0;
    while i < r.eq_count && *n + 1 < out.len() {
        let e = Lin::of(&r.eq[i]);
        out[*n] = e;
        *n += 1;
        if let Some(m) = e.scale(-1) {
            out[*n] = m;
            *n += 1;
        }
        i += 1;
    }
    if !bounds {
        return;
    }
    let mut d = 0;
    while d < DIMS {
        if r.mentions(d) {
            let (low, high) = r.bounds(&Lin::dim(d), &[]);
            if let Some(l) = low
                && *n < out.len()
                && let Some(x) = Lin::dim(d).add_constant(-l)
            {
                out[*n] = x;
                *n += 1;
            }
            if let Some(h) = high
                && *n < out.len()
                && let Some(x) = Lin::dim(d).combine(-1, &Lin::constant(h), 1)
            {
                out[*n] = x;
                *n += 1;
            }
        }
        d += 1;
    }
}

fn join_differences(a: &Relations, b: &Relations, out: &mut Relations) {
    let mut pinned = [false; DIMS];
    let mut i = 0;
    while i < a.eq_count {
        let r = a.eq[i];
        let mut count = 0;
        let mut only = DIMS;
        let mut d = 0;
        while d < DIMS {
            if r.a[d] != 0 {
                count += 1;
                only = d;
            }
            d += 1;
        }
        if count == 1 && only < DIMS {
            pinned[only] = true;
        }
        i += 1;
    }
    i = 0;
    while i < b.eq_count {
        let r = b.eq[i];
        let mut count = 0;
        let mut only = DIMS;
        let mut d = 0;
        while d < DIMS {
            if r.a[d] != 0 {
                count += 1;
                only = d;
            }
            d += 1;
        }
        if count == 1 && only < DIMS {
            pinned[only] = true;
        }
        i += 1;
    }
    let mut q = 0;
    while q < DIMS {
        if pinned[q] && a.mentions(q) && b.mentions(q) {
            let mut p = 0;
            while p < DIMS {
                if p != q
                    && a.mentions(p)
                    && b.mentions(p)
                    && let Some(diff) = Lin::dim(p).minus(&Lin::dim(q))
                {
                    let (la, _) = a.bounds(&diff, &[]);
                    let (lb, _) = b.bounds(&diff, &[]);
                    if let (Some(la), Some(lb)) = (la, lb) {
                        let lo = if la < lb { la } else { lb };
                        if let Some(cand) = diff.add_constant(-lo)
                            && !out.holds(&cand)
                        {
                            out.add_ge(&cand);
                        }
                    }
                }
                p += 1;
            }
        }
        q += 1;
    }
}

fn hull(a: &Relations, b: &Relations, out: &mut Relations) {
    let mut ga = [[0i64; COLUMNS]; COLUMNS];
    let mut gb = [[0i64; COLUMNS]; COLUMNS];
    let na = a.generators(&mut ga);
    let nb = b.generators(&mut gb);
    if na > COLUMNS || nb > COLUMNS {
        return;
    }
    let mut m = [[0i64; COLUMNS]; 2 * COLUMNS];
    let mut i = 0;
    while i < na {
        m[i] = ga[i];
        i += 1;
    }
    let mut j = 0;
    while j < nb {
        m[na + j] = gb[j];
        j += 1;
    }
    let mut eqs = [[0i64; COLUMNS]; COLUMNS];
    let count = null_space_rows(&m, na + nb, &mut eqs);
    if count > COLUMNS {
        return;
    }
    i = 0;
    while i < count {
        let mut l = Lin::constant(eqs[i][DIMS]);
        let mut k = 0;
        while k < DIMS {
            l.a[k] = eqs[i][k];
            k += 1;
        }
        out.add_eq(&l);
        i += 1;
    }
}

fn null_space(
    m: &[[i64; COLUMNS]; COLUMNS],
    rows: usize,
    out: &mut [[i64; COLUMNS]; COLUMNS],
) -> usize {
    let mut big = [[0i64; COLUMNS]; 2 * COLUMNS];
    let mut i = 0;
    while i < rows {
        big[i] = m[i];
        i += 1;
    }
    null_space_rows(&big, rows, out)
}

fn null_space_rows(
    m: &[[i64; COLUMNS]; 2 * COLUMNS],
    rows: usize,
    out: &mut [[i64; COLUMNS]; COLUMNS],
) -> usize {
    let mut r = *m;
    let mut pivots = [COLUMNS; COLUMNS];
    let mut rank = 0;
    let mut col = 0;
    while col < COLUMNS && rank < rows {
        let mut p = rank;
        while p < rows && r[p][col] == 0 {
            p += 1;
        }
        if p == rows {
            col += 1;
            continue;
        }
        r.swap(rank, p);
        let mut i = 0;
        while i < rows {
            if i != rank && r[i][col] != 0 {
                let a = r[rank][col];
                let b = r[i][col];
                let g = gcd(a, b);
                let mut k = 0;
                while k < COLUMNS {
                    let v = match (mul(r[i][k], a / g), mul(r[rank][k], b / g)) {
                        (Some(x), Some(y)) => x.checked_sub(y),
                        _ => None,
                    };
                    match v {
                        Some(v) => r[i][k] = v,
                        None => return COLUMNS + 1,
                    }
                    k += 1;
                }
                let mut g = 0;
                k = 0;
                while k < COLUMNS {
                    g = gcd(g, r[i][k]);
                    k += 1;
                }
                if g > 1 {
                    k = 0;
                    while k < COLUMNS {
                        r[i][k] /= g;
                        k += 1;
                    }
                }
            }
            i += 1;
        }
        pivots[rank] = col;
        rank += 1;
        col += 1;
    }
    let mut count = 0;
    let mut f = 0;
    while f < COLUMNS {
        let mut is_pivot = false;
        let mut i = 0;
        while i < rank {
            if pivots[i] == f {
                is_pivot = true;
            }
            i += 1;
        }
        if !is_pivot {
            let mut scale: i64 = 1;
            i = 0;
            while i < rank {
                let p = r[i][pivots[i]].abs();
                let g = gcd(scale, p);
                scale = match mul(scale / g, p) {
                    Some(s) => s,
                    None => return COLUMNS + 1,
                };
                i += 1;
            }
            let mut v = [0i64; COLUMNS];
            v[f] = scale;
            i = 0;
            while i < rank {
                let p = r[i][pivots[i]];
                let num = match mul(r[i][f], scale) {
                    Some(x) => -x,
                    None => return COLUMNS + 1,
                };
                if num % p != 0 {
                    return COLUMNS + 1;
                }
                v[pivots[i]] = num / p;
                i += 1;
            }
            let mut g = 0;
            i = 0;
            while i < COLUMNS {
                g = gcd(g, v[i]);
                i += 1;
            }
            if g > 1 {
                i = 0;
                while i < COLUMNS {
                    v[i] /= g;
                    i += 1;
                }
            }
            if count < COLUMNS {
                out[count] = v;
                count += 1;
            }
        }
        f += 1;
    }
    count
}
