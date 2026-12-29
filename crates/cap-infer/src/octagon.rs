// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Pure Base Rust O(n^3) Octagon Difference-Bound Matrix domain (`RETRO-023`,
//! `INF-013`, `INF-TST-007`, `OPTC-009`).
//!
//! Tracks `+/- x_i +/- x_j <= c` across up to 64 live integer variables using
//! off-stack `Arena` storage (zero stack bloat) and a deterministic step budget
//! that falls back fail-closed on pathological inputs.

pub mod oct_site_result;
pub mod oct_verdict;
pub mod octagon_spatial;

use cap_common::text::field::Field;
use cap_common::window::arena::Arena;

pub use crate::octagon::oct_site_result::OctSiteResult;
pub use crate::octagon::oct_verdict::OctVerdict;
pub use crate::octagon::octagon_spatial::OctagonSpatial;

pub const DEFAULT_OCTAGON_STEPS: u32 = 2_000_000;
pub const INF: i64 = i64::MAX / 4;
pub const MAX_OCT_SITES: usize = 64;
pub const OCT_DIMS: usize = 64;

const NO_VAR: usize = usize::MAX;

/// Difference-Bound Matrix over `2 * dims` signed variables (`v+ = 2*i`, `v- = 2*i+1`).
/// Entry `m[a, b] = c` encodes `v_b - v_a <= c`.
pub struct Octagon {
    dims: usize,
    size: usize,
    data: Option<Arena>,
    bottom: bool,
    closed: bool,
    budget_hit: bool,
    steps: u32,
}

impl Octagon {
    /// Constrain `x == c`.
    pub fn add_eq_const(&mut self, x: usize, c: i64) {
        self.add_le_const(x, c);
        self.add_ge_const(x, c);
    }

    /// Constrain `x == y + c`.
    pub fn add_eq_diff(&mut self, x: usize, y: usize, c: i64) {
        self.add_le_diff(x, y, c);
        if let Some(neg) = c.checked_neg() {
            self.add_le_diff(y, x, neg);
        }
    }

    /// Constrain `x >= c` (i.e. `-x <= -c`).
    pub fn add_ge_const(&mut self, x: usize, c: i64) {
        if self.bottom || x >= self.dims {
            return;
        }
        if let Some(neg_two_c) = c.checked_mul(-2) {
            self.tighten_cell(2 * x, 2 * x + 1, neg_two_c);
        }
    }

    /// Constrain `x <= c`.
    pub fn add_le_const(&mut self, x: usize, c: i64) {
        if self.bottom || x >= self.dims {
            return;
        }
        if let Some(two_c) = c.checked_mul(2) {
            self.tighten_cell(2 * x + 1, 2 * x, two_c);
        }
    }

    /// Constrain `x - y <= c`.
    pub fn add_le_diff(&mut self, x: usize, y: usize, c: i64) {
        if self.bottom || x >= self.dims || y >= self.dims {
            return;
        }
        if x == y {
            if c < 0 {
                self.bottom = true;
            }
            return;
        }
        self.tighten_cell(2 * y, 2 * x, c);
        self.tighten_cell(2 * x + 1, 2 * y + 1, c);
    }

    /// Constrain `-x - y <= c` (i.e. `x + y >= -c`).
    pub fn add_neg_sum_le(&mut self, x: usize, y: usize, c: i64) {
        if self.bottom || x >= self.dims || y >= self.dims {
            return;
        }
        self.tighten_cell(2 * y, 2 * x + 1, c);
        self.tighten_cell(2 * x, 2 * y + 1, c);
    }

    /// Constrain `x + y <= c`.
    pub fn add_sum_le(&mut self, x: usize, y: usize, c: i64) {
        if self.bottom || x >= self.dims || y >= self.dims {
            return;
        }
        self.tighten_cell(2 * y + 1, 2 * x, c);
        self.tighten_cell(2 * x + 1, 2 * y, c);
    }

    /// Assign `x := c`.
    pub fn assign_const(&mut self, x: usize, c: i64) {
        if self.bottom || x >= self.dims {
            return;
        }
        self.forget(x);
        self.add_eq_const(x, c);
    }

    /// Assign `x := y + c` (supports `x == y` in-place increment/decrement!).
    pub fn assign_var_plus(&mut self, x: usize, y: usize, c: i64, max_steps: u32) {
        if self.bottom || x >= self.dims || y >= self.dims {
            return;
        }
        if !self.closed {
            self.close(max_steps);
        }
        if self.bottom || self.budget_hit {
            return;
        }
        if x == y {
            // Shift all constraints involving x: x' = x + c.
            let p = 2 * x;
            let m = 2 * x + 1;
            let mut i = 0;
            while i < self.size {
                if i != p && i != m {
                    // v_p - v_i <= d  =>  (v_p + c) - v_i <= d + c
                    let v1 = self.get_cell(i, p);
                    if v1 < INF {
                        self.set_cell(i, p, sat_add(v1, c));
                    }
                    // v_i - v_p <= d  =>  v_i - (v_p + c) <= d - c
                    let v2 = self.get_cell(p, i);
                    if v2 < INF {
                        self.set_cell(p, i, sat_add(v2, c.saturating_neg()));
                    }
                    // v_m - v_i <= d  =>  (-x - c) - v_i <= d - c
                    let v3 = self.get_cell(i, m);
                    if v3 < INF {
                        self.set_cell(i, m, sat_add(v3, c.saturating_neg()));
                    }
                    // v_i - v_m <= d  =>  v_i - (-x - c) <= d + c
                    let v4 = self.get_cell(m, i);
                    if v4 < INF {
                        self.set_cell(m, i, sat_add(v4, c));
                    }
                }
                i += 1;
            }
            let up = self.get_cell(m, p);
            if up < INF {
                self.set_cell(m, p, sat_add(up, c.saturating_mul(2)));
            }
            let lo = self.get_cell(p, m);
            if lo < INF {
                self.set_cell(p, m, sat_add(lo, c.saturating_mul(-2)));
            }
            self.closed = false;
            return;
        }
        self.forget(x);
        self.add_eq_diff(x, y, c);
    }

    pub fn budget_exceeded(&self) -> bool {
        self.budget_hit
    }

    pub fn clone_oct(&self) -> Option<Octagon> {
        let total = self.size * self.size;
        let mut arena = Arena::new(8, total)?;
        let src = self.data.as_ref()?;
        let mut buf = [0u8; 8];
        let mut i = 0;
        while i < total {
            if !src.get(i, &mut buf) {
                arena.free();
                return None;
            }
            if arena.push(&buf).is_none() {
                arena.free();
                return None;
            }
            i += 1;
        }
        Some(Octagon {
            dims: self.dims,
            size: self.size,
            data: Some(arena),
            bottom: self.bottom,
            closed: self.closed,
            budget_hit: self.budget_hit,
            steps: self.steps,
        })
    }

    /// Run strong integer Octagon closure (Floyd-Warshall + tightening + strengthening)
    /// bounded strictly by `max_steps`. On budget exhaustion, resets conservatively to top
    /// and sets `budget_hit = true` (fail-closed -> `:unproven`).
    pub fn close(&mut self, max_steps: u32) -> bool {
        if self.bottom {
            return false;
        }
        if self.closed {
            return true;
        }
        let n = self.size;
        let mut k = 0;
        while k < n {
            let mut i = 0;
            while i < n {
                let mik = self.get_cell(i, k);
                if mik < INF {
                    let mut j = 0;
                    while j < n {
                        self.steps = self.steps.saturating_add(1);
                        if self.steps > max_steps {
                            self.fail_closed_top();
                            return true;
                        }
                        let mkj = self.get_cell(k, j);
                        if mkj < INF {
                            let cand = sat_add(mik, mkj);
                            if cand < self.get_cell(i, j) {
                                self.set_cell(i, j, cand);
                            }
                        }
                        j += 1;
                    }
                }
                i += 1;
            }
            k += 1;
        }
        // Check negative cycles on diagonal + integer tightening.
        let mut i = 0;
        while i < n {
            if self.get_cell(i, i) < 0 {
                self.bottom = true;
                self.closed = true;
                return false;
            }
            let opp = i ^ 1;
            let bound = self.get_cell(i, opp);
            if bound < INF {
                let tight = floor_div2(bound) * 2;
                self.set_cell(i, opp, tight);
            }
            i += 1;
        }
        // Strengthening: m[i, j] = min(m[i, j], (m[i, i^1] + m[j^1, j]) / 2).
        let mut i = 0;
        while i < n {
            let bi = self.get_cell(i, i ^ 1);
            if bi < INF {
                let mut j = 0;
                while j < n {
                    let bj = self.get_cell(j ^ 1, j);
                    if bj < INF {
                        let cand = floor_div2(sat_add(bi, bj));
                        if cand < self.get_cell(i, j) {
                            self.set_cell(i, j, cand);
                        }
                    }
                    j += 1;
                }
            }
            i += 1;
        }
        let mut d = 0;
        while d < n {
            if self.get_cell(d, d) < 0 {
                self.bottom = true;
                self.closed = true;
                return false;
            }
            d += 1;
        }
        self.closed = true;
        true
    }

    pub fn dims(&self) -> usize {
        self.dims
    }

    /// Returns true if `x >= c` is entailed.
    pub fn entails_ge_const(&mut self, x: usize, c: i64, max_steps: u32) -> bool {
        if self.bottom {
            return true;
        }
        if x >= self.dims {
            return false;
        }
        self.close(max_steps);
        if self.bottom {
            return true;
        }
        if self.budget_hit {
            return false;
        }
        match c.checked_mul(-2) {
            Some(bound) => self.get_cell(2 * x, 2 * x + 1) <= bound,
            None => false,
        }
    }

    /// Returns true if `x <= c` is entailed.
    pub fn entails_le_const(&mut self, x: usize, c: i64, max_steps: u32) -> bool {
        if self.bottom {
            return true;
        }
        if x >= self.dims {
            return false;
        }
        self.close(max_steps);
        if self.bottom {
            return true;
        }
        if self.budget_hit {
            return false;
        }
        match c.checked_mul(2) {
            Some(bound) => self.get_cell(2 * x + 1, 2 * x) <= bound,
            None => false,
        }
    }

    /// Returns true if `x - y <= c` is entailed.
    pub fn entails_le_diff(&mut self, x: usize, y: usize, c: i64, max_steps: u32) -> bool {
        if self.bottom {
            return true;
        }
        if x >= self.dims || y >= self.dims {
            return false;
        }
        self.close(max_steps);
        if self.bottom {
            return true;
        }
        if self.budget_hit {
            return false;
        }
        self.get_cell(2 * y, 2 * x) <= c
    }

    fn fail_closed_top(&mut self) {
        self.budget_hit = true;
        self.bottom = false;
        let mut i = 0;
        while i < self.size {
            let mut j = 0;
            while j < self.size {
                self.set_cell(i, j, if i == j { 0 } else { INF });
                j += 1;
            }
            i += 1;
        }
        self.closed = true;
    }

    pub fn finish(&mut self) {
        if let Some(a) = &mut self.data {
            a.free();
        }
        self.data = None;
    }

    /// Forget all constraints mentioning variable `x` (sound projection).
    pub fn forget(&mut self, x: usize) {
        if self.bottom || x >= self.dims {
            return;
        }
        let p = 2 * x;
        let m = 2 * x + 1;
        let mut i = 0;
        while i < self.size {
            if i != p {
                self.set_cell(p, i, INF);
                self.set_cell(i, p, INF);
            }
            if i != m {
                self.set_cell(m, i, INF);
                self.set_cell(i, m, INF);
            }
            i += 1;
        }
        self.set_cell(p, p, 0);
        self.set_cell(m, m, 0);
    }

    fn get_cell(&self, row: usize, col: usize) -> i64 {
        let arena = match &self.data {
            Some(a) => a,
            None => return INF,
        };
        let mut buf = [0u8; 8];
        if arena.get(row * self.size + col, &mut buf) {
            Field::get64(&buf, 0) as i64
        } else {
            INF
        }
    }

    pub fn is_bottom(&self) -> bool {
        self.bottom
    }

    /// Sound upper-bound join (pointwise max after closure).
    pub fn join(&mut self, other: &mut Octagon, max_steps: u32) {
        if other.bottom {
            return;
        }
        if self.bottom {
            if let Some(copy) = other.clone_oct() {
                self.finish();
                *self = copy;
            }
            return;
        }
        self.close(max_steps);
        other.close(max_steps);
        if self.budget_hit || other.budget_hit {
            self.fail_closed_top();
            return;
        }
        let n = if self.size < other.size {
            self.size
        } else {
            other.size
        };
        let mut i = 0;
        while i < n {
            let mut j = 0;
            while j < n {
                let a = self.get_cell(i, j);
                let b = other.get_cell(i, j);
                let m = if a > b { a } else { b };
                self.set_cell(i, j, m);
                j += 1;
            }
            i += 1;
        }
        self.closed = false;
    }

    pub fn new(dims: usize) -> Option<Octagon> {
        let dims = dims.clamp(1, OCT_DIMS);
        let size = dims * 2;
        let total = size * size;
        let mut arena = Arena::new(8, total)?;
        let mut inf_bytes = [0u8; 8];
        Field::put64(&mut inf_bytes, 0, INF as u64);
        let mut zero_bytes = [0u8; 8];
        Field::put64(&mut zero_bytes, 0, 0);
        let mut i = 0;
        while i < size {
            let mut j = 0;
            while j < size {
                if i == j {
                    arena.push(&zero_bytes)?;
                } else {
                    arena.push(&inf_bytes)?;
                }
                j += 1;
            }
            i += 1;
        }
        Some(Octagon {
            dims,
            size,
            data: Some(arena),
            bottom: false,
            closed: true,
            budget_hit: false,
            steps: 0,
        })
    }

    /// Proves `0 <= idx < len`.
    pub fn proves_in_bounds(&mut self, idx: usize, len: usize, max_steps: u32) -> bool {
        self.entails_ge_const(idx, 0, max_steps) && self.entails_le_diff(idx, len, -1, max_steps)
    }

    /// Proves definite out-of-bounds (`idx < 0` or `idx >= len`).
    pub fn proves_out_of_bounds(&mut self, idx: usize, len: usize, max_steps: u32) -> bool {
        if self.bottom {
            return false;
        }
        self.entails_le_const(idx, -1, max_steps) || self.entails_le_diff(len, idx, 0, max_steps)
    }

    fn set_cell(&mut self, row: usize, col: usize, value: i64) {
        if let Some(arena) = &self.data {
            let mut buf = [0u8; 8];
            Field::put64(&mut buf, 0, value as u64);
            let _ = arena.set(row * self.size + col, &buf);
        }
    }

    pub fn steps_used(&self) -> u32 {
        self.steps
    }

    fn tighten_cell(&mut self, row: usize, col: usize, value: i64) {
        let cur = self.get_cell(row, col);
        if value < cur {
            self.set_cell(row, col, value);
            self.closed = false;
        }
    }

    /// Widening operator: drops any bound that grew relative to `self`.
    pub fn widen(&mut self, next_state: &mut Octagon, max_steps: u32) {
        if next_state.bottom {
            return;
        }
        if self.bottom {
            if let Some(copy) = next_state.clone_oct() {
                self.finish();
                *self = copy;
            }
            return;
        }
        self.close(max_steps);
        next_state.close(max_steps);
        if self.budget_hit || next_state.budget_hit {
            self.fail_closed_top();
            return;
        }
        let n = if self.size < next_state.size {
            self.size
        } else {
            next_state.size
        };
        let mut i = 0;
        while i < n {
            let mut j = 0;
            while j < n {
                let a = self.get_cell(i, j);
                let b = next_state.get_cell(i, j);
                if b > a {
                    self.set_cell(i, j, INF);
                }
                j += 1;
            }
            i += 1;
        }
        self.closed = false;
    }
}

fn floor_div2(x: i64) -> i64 {
    if x >= 0 {
        x / 2
    } else {
        (x - 1) / 2
    }
}

fn sat_add(a: i64, b: i64) -> i64 {
    if a >= INF || b >= INF {
        return INF;
    }
    match a.checked_add(b) {
        Some(v) if v < INF => v,
        _ => INF,
    }
}
