// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Pure Base Rust O(n^3) Octagon Difference-Bound Matrix domain (`RETRO-023`,
//! `INF-013`, `INF-TST-007`, `OPTC-009`).
//!
//! Tracks `+/- x_i +/- x_j <= c` across up to 64 live integer variables using
//! off-stack `Arena` storage (zero stack bloat) and a deterministic step budget
//! that falls back fail-closed on pathological inputs.

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::span::Span;
use cap_common::system::system::System;
use cap_common::text::field::Field;
use cap_common::window::arena::Arena;

use crate::error::Error;
use crate::source::{binding_name, child, get, head, integer, is_map, is_vector, lookup, next, span, symbol};
use crate::text::Name;

pub const OCT_DIMS: usize = 64;
pub const DEFAULT_OCTAGON_STEPS: u32 = 2_000_000;
pub const INF: i64 = i64::MAX / 4;

fn sat_add(a: i64, b: i64) -> i64 {
    if a >= INF || b >= INF {
        return INF;
    }
    match a.checked_add(b) {
        Some(v) if v < INF => v,
        _ => INF,
    }
}

fn floor_div2(x: i64) -> i64 {
    if x >= 0 {
        x / 2
    } else {
        (x - 1) / 2
    }
}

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

    pub fn finish(&mut self) {
        if let Some(a) = &mut self.data {
            a.free();
        }
        self.data = None;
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

    pub fn dims(&self) -> usize {
        self.dims
    }

    pub fn is_bottom(&self) -> bool {
        self.bottom
    }

    pub fn budget_exceeded(&self) -> bool {
        self.budget_hit
    }

    pub fn steps_used(&self) -> u32 {
        self.steps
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

    fn set_cell(&mut self, row: usize, col: usize, value: i64) {
        if let Some(arena) = &self.data {
            let mut buf = [0u8; 8];
            Field::put64(&mut buf, 0, value as u64);
            let _ = arena.set(row * self.size + col, &buf);
        }
    }

    fn tighten_cell(&mut self, row: usize, col: usize, value: i64) {
        let cur = self.get_cell(row, col);
        if value < cur {
            self.set_cell(row, col, value);
            self.closed = false;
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

    /// Constrain `x + y <= c`.
    pub fn add_sum_le(&mut self, x: usize, y: usize, c: i64) {
        if self.bottom || x >= self.dims || y >= self.dims {
            return;
        }
        self.tighten_cell(2 * y + 1, 2 * x, c);
        self.tighten_cell(2 * x + 1, 2 * y, c);
    }

    /// Constrain `-x - y <= c` (i.e. `x + y >= -c`).
    pub fn add_neg_sum_le(&mut self, x: usize, y: usize, c: i64) {
        if self.bottom || x >= self.dims || y >= self.dims {
            return;
        }
        self.tighten_cell(2 * y, 2 * x + 1, c);
        self.tighten_cell(2 * x, 2 * y + 1, c);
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

    /// Constrain `x >= c` (i.e. `-x <= -c`).
    pub fn add_ge_const(&mut self, x: usize, c: i64) {
        if self.bottom || x >= self.dims {
            return;
        }
        if let Some(neg_two_c) = c.checked_mul(-2) {
            self.tighten_cell(2 * x, 2 * x + 1, neg_two_c);
        }
    }

    /// Constrain `x == y + c`.
    pub fn add_eq_diff(&mut self, x: usize, y: usize, c: i64) {
        self.add_le_diff(x, y, c);
        if let Some(neg) = c.checked_neg() {
            self.add_le_diff(y, x, neg);
        }
    }

    /// Constrain `x == c`.
    pub fn add_eq_const(&mut self, x: usize, c: i64) {
        self.add_le_const(x, c);
        self.add_ge_const(x, c);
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
}

pub const MAX_OCT_SITES: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OctVerdict {
    Proven,
    OutOfBounds,
    Unknown,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct OctSiteResult {
    pub node: u32,
    pub span: Span,
    pub ptr: Name,
    pub verdict: OctVerdict,
}

/// LISP-direct Octagon DBM spatial bounds analyzer scaling up to 64 live integer variables.
pub struct OctagonSpatial {
    pub vars: [Name; OCT_DIMS],
    pub nonneg: [bool; OCT_DIMS],
    pub var_count: usize,
    pub ptr_names: [Name; OCT_DIMS],
    pub ptr_len_var: [usize; OCT_DIMS],
    pub ptr_len_const: [i64; OCT_DIMS],
    pub ptr_has_const_len: [bool; OCT_DIMS],
    pub ptr_count: usize,
    pub results: [OctSiteResult; MAX_OCT_SITES],
    pub result_count: usize,
    pub budget_exceeded: bool,
    max_steps: u32,
}

const NO_VAR: usize = usize::MAX;

impl OctagonSpatial {
    pub fn new(max_steps: u32) -> OctagonSpatial {
        let dummy = OctSiteResult {
            node: NO_NODE,
            span: Span::new(0, cap_common::lisp::position::Position::new(), 0),
            ptr: Name::new(),
            verdict: OctVerdict::Unknown,
        };
        OctagonSpatial {
            vars: [Name::new(); OCT_DIMS],
            nonneg: [false; OCT_DIMS],
            var_count: 0,
            ptr_names: [Name::new(); OCT_DIMS],
            ptr_len_var: [NO_VAR; OCT_DIMS],
            ptr_len_const: [0; OCT_DIMS],
            ptr_has_const_len: [false; OCT_DIMS],
            ptr_count: 0,
            results: [dummy; MAX_OCT_SITES],
            result_count: 0,
            budget_exceeded: false,
            max_steps,
        }
    }

    fn intern_var(&mut self, name: Name, nonneg: bool) -> Option<usize> {
        let mut i = 0;
        while i < self.var_count {
            if self.vars[i] == name {
                if nonneg {
                    self.nonneg[i] = true;
                }
                return Some(i);
            }
            i += 1;
        }
        if self.var_count >= OCT_DIMS {
            return None;
        }
        let id = self.var_count;
        self.vars[id] = name;
        self.nonneg[id] = nonneg;
        self.var_count += 1;
        Some(id)
    }

    fn find_var(&self, name: &Name) -> Option<usize> {
        let mut i = 0;
        while i < self.var_count {
            if self.vars[i] == *name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn set_ptr_len_var(&mut self, ptr: Name, len_var: usize) {
        let mut i = 0;
        while i < self.ptr_count {
            if self.ptr_names[i] == ptr {
                self.ptr_len_var[i] = len_var;
                self.ptr_has_const_len[i] = false;
                return;
            }
            i += 1;
        }
        if self.ptr_count < OCT_DIMS {
            let idx = self.ptr_count;
            self.ptr_names[idx] = ptr;
            self.ptr_len_var[idx] = len_var;
            self.ptr_has_const_len[idx] = false;
            self.ptr_count += 1;
        }
    }

    fn set_ptr_len_const(&mut self, ptr: Name, len_val: i64) {
        let mut i = 0;
        while i < self.ptr_count {
            if self.ptr_names[i] == ptr {
                self.ptr_len_var[i] = NO_VAR;
                self.ptr_len_const[i] = len_val;
                self.ptr_has_const_len[i] = true;
                return;
            }
            i += 1;
        }
        if self.ptr_count < OCT_DIMS {
            let idx = self.ptr_count;
            self.ptr_names[idx] = ptr;
            self.ptr_len_var[idx] = NO_VAR;
            self.ptr_len_const[idx] = len_val;
            self.ptr_has_const_len[idx] = true;
            self.ptr_count += 1;
        }
    }

    fn find_ptr(&self, ptr: &Name) -> Option<usize> {
        let mut i = 0;
        while i < self.ptr_count {
            if self.ptr_names[i] == *ptr {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn is_unsigned_type(system: &mut System, nodes: &mut Nodes, ty_node: u32) -> Result<bool, Error> {
        if let Some(s) = symbol(system, nodes, ty_node)? {
            return Ok(s.is(b"usize")
                || s.is(b"u8")
                || s.is(b"u16")
                || s.is(b"u32")
                || s.is(b"u64")
                || s.is(b"u128")
                || s.is(b"ptraddr"));
        }
        Ok(false)
    }

    fn is_int_type(system: &mut System, nodes: &mut Nodes, ty_node: u32) -> Result<bool, Error> {
        if Self::is_unsigned_type(system, nodes, ty_node)? {
            return Ok(true);
        }
        if let Some(s) = symbol(system, nodes, ty_node)? {
            return Ok(s.is(b"isize")
                || s.is(b"i8")
                || s.is(b"i16")
                || s.is(b"i32")
                || s.is(b"i64")
                || s.is(b"i128"));
        }
        Ok(false)
    }

    /// Analyse a canonical CAP LISP `(defn ...)` form using the 64-dim Octagon DBM.
    pub fn analyse_function(
        system: &mut System,
        nodes: &mut Nodes,
        max_steps: u32,
    ) -> Result<OctagonSpatial, Error> {
        let mut analysis = OctagonSpatial::new(max_steps);
        let h = match head(system, nodes, 0)? {
            Some(h) if h.is(b"defn") => h,
            _ => return Ok(analysis),
        };
        let _ = h;
        let name_node = child(system, nodes, 0, 1)?;
        let mut at = next(system, nodes, name_node)?;
        if is_map(system, nodes, at)? {
            at = next(system, nodes, at)?;
        }
        // First collect all integer variables and pointer length annotations from params + body.
        let params_node = at;
        let ret_node = next(system, nodes, params_node)?;
        let first_body = if ret_node != NO_NODE {
            next(system, nodes, ret_node)?
        } else {
            NO_NODE
        };

        // Pass 1: collect params (so `counted-by` can reference any param).
        let mut deferred_ptr = [Name::new(); OCT_DIMS];
        let mut deferred_len = [Name::new(); OCT_DIMS];
        let mut deferred_count = 0usize;
        if is_vector(system, nodes, params_node)? {
            let mut p = get(system, nodes, params_node)?.first;
            while p != NO_NODE {
                let (pn, _) = binding_name(system, nodes, p)?;
                let pname = symbol(system, nodes, pn)?;
                let ty = next(system, nodes, p)?;
                if ty == NO_NODE {
                    break;
                }
                let mut after = next(system, nodes, ty)?;
                let mut attr_map = NO_NODE;
                if after != NO_NODE && is_map(system, nodes, after)? {
                    attr_map = after;
                    after = next(system, nodes, after)?;
                }
                if let Some(name) = pname {
                    if Self::is_int_type(system, nodes, ty)? {
                        let nonneg = Self::is_unsigned_type(system, nodes, ty)?;
                        let _ = analysis.intern_var(name, nonneg);
                    } else if attr_map != NO_NODE {
                        let cb = lookup(system, nodes, attr_map, b":counted-by")?;
                        if cb != NO_NODE {
                            if let Some(cval) = integer(system, nodes, cb)? {
                                analysis.set_ptr_len_const(name, cval);
                            } else if let Some(lname) = symbol(system, nodes, cb)?
                                && deferred_count < OCT_DIMS
                            {
                                deferred_ptr[deferred_count] = name;
                                deferred_len[deferred_count] = lname;
                                deferred_count += 1;
                            }
                        }
                    }
                }
                p = after;
            }
        }
        // Pass 1b: collect let-bound integer variables across body so Octagon has exact dims.
        let mut cur = first_body;
        while cur != NO_NODE {
            analysis.collect_vars(system, nodes, cur, 0)?;
            cur = next(system, nodes, cur)?;
        }
        let mut di = 0;
        while di < deferred_count {
            if let Some(v) = analysis.find_var(&deferred_len[di]) {
                analysis.set_ptr_len_var(deferred_ptr[di], v);
            }
            di += 1;
        }
        if analysis.var_count == 0 {
            return Ok(analysis);
        }
        let mut oct = match Octagon::new(analysis.var_count) {
            Some(o) => o,
            None => return Ok(analysis),
        };
        let mut i = 0;
        while i < analysis.var_count {
            if analysis.nonneg[i] {
                oct.add_ge_const(i, 0);
            }
            i += 1;
        }
        let mut cur = first_body;
        while cur != NO_NODE {
            analysis.walk(system, nodes, &mut oct, cur, 0)?;
            cur = next(system, nodes, cur)?;
        }
        if oct.budget_exceeded() {
            analysis.budget_exceeded = true;
        }
        oct.finish();
        Ok(analysis)
    }

    fn collect_vars(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: u32,
        depth: u32,
    ) -> Result<(), Error> {
        if node == NO_NODE || depth > 128 {
            return Ok(());
        }
        if let Some(h) = head(system, nodes, node)?
            && h.is(b"let")
        {
            let bindings = child(system, nodes, node, 1)?;
            if is_vector(system, nodes, bindings)? {
                let mut b = get(system, nodes, bindings)?.first;
                while b != NO_NODE {
                    let (bn, _) = binding_name(system, nodes, b)?;
                    let val = next(system, nodes, b)?;
                    if val == NO_NODE {
                        break;
                    }
                    if let Some(vname) = symbol(system, nodes, bn)? {
                        let nonneg = self.expr_is_unsigned(system, nodes, val)?;
                        if self.expr_is_int_like(system, nodes, val)? {
                            let _ = self.intern_var(vname, nonneg);
                        }
                    }
                    self.collect_vars(system, nodes, val, depth + 1)?;
                    b = next(system, nodes, val)?;
                }
            }
            let mut body = next(system, nodes, bindings)?;
            while body != NO_NODE {
                self.collect_vars(system, nodes, body, depth + 1)?;
                body = next(system, nodes, body)?;
            }
            return Ok(());
        }
        let n = get(system, nodes, node)?;
        let mut c = n.first;
        while c != NO_NODE {
            self.collect_vars(system, nodes, c, depth + 1)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    fn expr_is_unsigned(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        expr: u32,
    ) -> Result<bool, Error> {
        if let Some(h) = head(system, nodes, expr)?
            && (h.is(b"the") || h.is(b"cast"))
        {
            let ty = child(system, nodes, expr, 1)?;
            return Self::is_unsigned_type(system, nodes, ty);
        }
        Ok(false)
    }

    fn expr_is_int_like(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        expr: u32,
    ) -> Result<bool, Error> {
        if integer(system, nodes, expr)?.is_some() {
            return Ok(true);
        }
        if let Some(s) = symbol(system, nodes, expr)? {
            return Ok(self.find_var(&s).is_some());
        }
        if let Some(h) = head(system, nodes, expr)? {
            let w = h.get();
            if w == b"the" || w == b"cast" {
                let ty = child(system, nodes, expr, 1)?;
                return Self::is_int_type(system, nodes, ty);
            }
            if w.starts_with(b"add.") || w.starts_with(b"sub.") || w == b"len" {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Parse an integer expression into `(Option<var_idx>, constant_offset)`.
    fn parse_linear(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        expr: u32,
    ) -> Result<Option<(Option<usize>, i64)>, Error> {
        if expr == NO_NODE {
            return Ok(None);
        }
        if let Some(c) = integer(system, nodes, expr)? {
            return Ok(Some((None, c)));
        }
        if let Some(s) = symbol(system, nodes, expr)? {
            return Ok(match self.find_var(&s) {
                Some(v) => Some((Some(v), 0)),
                None => None,
            });
        }
        if let Some(h) = head(system, nodes, expr)? {
            let w = h.get();
            if w == b"the" || w == b"cast" {
                let inner = child(system, nodes, expr, 2)?;
                return self.parse_linear(system, nodes, inner);
            }
            if w.starts_with(b"add.") || w.starts_with(b"sub.") {
                let a = child(system, nodes, expr, 1)?;
                let b = child(system, nodes, expr, 2)?;
                let pa = self.parse_linear(system, nodes, a)?;
                let pb = self.parse_linear(system, nodes, b)?;
                if let (Some((va, ca)), Some((vb, cb))) = (pa, pb) {
                    if w.starts_with(b"add.") {
                        if va.is_none() {
                            return Ok(match ca.checked_add(cb) {
                                Some(c) => Some((vb, c)),
                                None => None,
                            });
                        }
                        if vb.is_none() {
                            return Ok(match ca.checked_add(cb) {
                                Some(c) => Some((va, c)),
                                None => None,
                            });
                        }
                    } else if vb.is_none() {
                        return Ok(match ca.checked_sub(cb) {
                            Some(c) => Some((va, c)),
                            None => None,
                        });
                    }
                }
            }
        }
        Ok(None)
    }

    fn assume_cond(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        oct: &mut Octagon,
        cond: u32,
        truth: bool,
    ) -> Result<(), Error> {
        if cond == NO_NODE || oct.is_bottom() {
            return Ok(());
        }
        let h = match head(system, nodes, cond)? {
            Some(h) => h,
            None => return Ok(()),
        };
        let w = h.get();
        let a1 = child(system, nodes, cond, 1)?;
        let a2 = child(system, nodes, cond, 2)?;
        if w == b"not" {
            return self.assume_cond(system, nodes, oct, a1, !truth);
        }
        if (w == b"and" || w == b"and-then") && truth {
            self.assume_cond(system, nodes, oct, a1, true)?;
            return self.assume_cond(system, nodes, oct, a2, true);
        }
        if (w == b"or" || w == b"or-else") && !truth {
            self.assume_cond(system, nodes, oct, a1, false)?;
            return self.assume_cond(system, nodes, oct, a2, false);
        }
        let lhs = match self.parse_linear(system, nodes, a1)? {
            Some(v) => v,
            None => return Ok(()),
        };
        let rhs = match self.parse_linear(system, nodes, a2)? {
            Some(v) => v,
            None => return Ok(()),
        };
        // Normalize all comparisons into `(p1, p2, strict_or_eq)`:
        // kind: 0 = p1 < p2, 1 = p1 <= p2, 2 = p1 == p2
        let (p1, p2, kind) = match (w, truth) {
            (b"lt", true) | (b"ge", false) => (lhs, rhs, 0u8),
            (b"le", true) | (b"gt", false) => (lhs, rhs, 1u8),
            (b"gt", true) | (b"le", false) => (rhs, lhs, 0u8),
            (b"ge", true) | (b"lt", false) => (rhs, lhs, 1u8),
            (b"eq", true) | (b"ne", false) => (lhs, rhs, 2u8),
            _ => return Ok(()),
        };
        let adj = if kind == 0 { -1i64 } else { 0i64 };
        match (p1, p2) {
            ((Some(vx), cx), (Some(vy), cy)) => {
                if let Some(diff) = cy.checked_sub(cx)
                    && let Some(d) = diff.checked_add(adj)
                {
                    if kind == 2 {
                        oct.add_eq_diff(vx, vy, d);
                    } else {
                        oct.add_le_diff(vx, vy, d);
                    }
                }
            }
            ((Some(vx), cx), (None, cy)) => {
                if let Some(diff) = cy.checked_sub(cx)
                    && let Some(d) = diff.checked_add(adj)
                {
                    if kind == 2 {
                        oct.add_eq_const(vx, d);
                    } else {
                        oct.add_le_const(vx, d);
                    }
                }
            }
            ((None, cx), (Some(vy), cy)) => {
                if let Some(diff) = cx.checked_sub(cy)
                    && let Some(d) = diff.checked_sub(adj)
                {
                    if kind == 2 {
                        oct.add_eq_const(vy, d);
                    } else {
                        oct.add_ge_const(vy, d);
                    }
                }
            }
            ((None, cx), (None, cy)) => {
                let sat = match kind {
                    0 => cx < cy,
                    1 => cx <= cy,
                    _ => cx == cy,
                };
                if !sat {
                    oct.bottom = true;
                }
            }
        }
        oct.close(self.max_steps);
        Ok(())
    }

    fn record_site(&mut self, node: u32, sp: Span, ptr: Name, verdict: OctVerdict) {
        if self.result_count < MAX_OCT_SITES {
            self.results[self.result_count] = OctSiteResult {
                node,
                span: sp,
                ptr,
                verdict,
            };
            self.result_count += 1;
        }
    }

    fn check_index(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        oct: &mut Octagon,
        node: u32,
        ptr_node: u32,
        idx_node: u32,
    ) -> Result<(), Error> {
        let ptr = match symbol(system, nodes, ptr_node)? {
            Some(p) => p,
            None => return Ok(()),
        };
        let p_idx = match self.find_ptr(&ptr) {
            Some(i) => i,
            None => return Ok(()),
        };
        let idx_lin = match self.parse_linear(system, nodes, idx_node)? {
            Some(l) => l,
            None => {
                let sp = span(system, nodes, node)?;
                self.record_site(node, sp, ptr, OctVerdict::Unknown);
                return Ok(());
            }
        };
        let sp = span(system, nodes, node)?;
        let verdict = match idx_lin {
            (Some(vi), ci) => {
                if self.ptr_has_const_len[p_idx] {
                    let len_c = self.ptr_len_const[p_idx];
                    let ge0 = match ci.checked_neg() {
                        Some(lo) => oct.entails_ge_const(vi, lo, self.max_steps),
                        None => false,
                    };
                    let lt_len = match len_c.checked_sub(ci) {
                        Some(v) => match v.checked_sub(1) {
                            Some(hi) => oct.entails_le_const(vi, hi, self.max_steps),
                            None => false,
                        },
                        None => false,
                    };
                    let oob_hi = match len_c.checked_sub(ci) {
                        Some(hi) => oct.entails_ge_const(vi, hi, self.max_steps),
                        None => false,
                    };
                    let oob_lo = match ci.checked_neg() {
                        Some(lo) => match lo.checked_sub(1) {
                            Some(hi) => oct.entails_le_const(vi, hi, self.max_steps),
                            None => false,
                        },
                        None => false,
                    };
                    if ge0 && lt_len {
                        OctVerdict::Proven
                    } else if oob_hi || oob_lo {
                        OctVerdict::OutOfBounds
                    } else {
                        OctVerdict::Unknown
                    }
                } else {
                    let lv = self.ptr_len_var[p_idx];
                    if lv != NO_VAR {
                        let ge0 = match ci.checked_neg() {
                            Some(lo) => oct.entails_ge_const(vi, lo, self.max_steps),
                            None => false,
                        };
                        let lt_len = match ci.checked_neg() {
                            Some(v) => match v.checked_sub(1) {
                                Some(d) => oct.entails_le_diff(vi, lv, d, self.max_steps),
                                None => false,
                            },
                            None => false,
                        };
                        let oob_lo = match ci.checked_neg() {
                            Some(lo) => match lo.checked_sub(1) {
                                Some(hi) => oct.entails_le_const(vi, hi, self.max_steps),
                                None => false,
                            },
                            None => false,
                        };
                        let oob = oct.entails_le_diff(lv, vi, ci, self.max_steps) || oob_lo;
                        if ge0 && lt_len {
                            OctVerdict::Proven
                        } else if oob {
                            OctVerdict::OutOfBounds
                        } else {
                            OctVerdict::Unknown
                        }
                    } else {
                        OctVerdict::Unknown
                    }
                }
            }
            (None, ci) => {
                if self.ptr_has_const_len[p_idx] {
                    let len_c = self.ptr_len_const[p_idx];
                    if ci >= 0 && ci < len_c {
                        OctVerdict::Proven
                    } else {
                        OctVerdict::OutOfBounds
                    }
                } else {
                    let lv = self.ptr_len_var[p_idx];
                    if lv != NO_VAR {
                        if ci < 0 {
                            OctVerdict::OutOfBounds
                        } else {
                            let ok = match ci.checked_add(1) {
                                Some(req) => oct.entails_ge_const(lv, req, self.max_steps),
                                None => false,
                            };
                            if ok {
                                OctVerdict::Proven
                            } else if oct.entails_le_const(lv, ci, self.max_steps) {
                                OctVerdict::OutOfBounds
                            } else {
                                OctVerdict::Unknown
                            }
                        }
                    } else {
                        OctVerdict::Unknown
                    }
                }
            }
        };
        self.record_site(node, sp, ptr, verdict);
        Ok(())
    }

    fn note_ptr_alloc(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        ptr: Name,
        init: u32,
    ) -> Result<(), Error> {
        let mut expr = init;
        if let Some(h) = head(system, nodes, expr)?
            && h.is(b"the")
        {
            let ty = child(system, nodes, expr, 1)?;
            if let Some(th) = head(system, nodes, ty)?
                && th.is(b"array")
            {
                let count_node = child(system, nodes, ty, 2)?;
                if let Some(c) = integer(system, nodes, count_node)? {
                    self.set_ptr_len_const(ptr, c);
                    return Ok(());
                }
            }
            expr = child(system, nodes, expr, 2)?;
        }
        if let Some(h) = head(system, nodes, expr)?
            && (h.is(b"c/malloc") || h.is(b"malloc"))
        {
            let sz = child(system, nodes, expr, 1)?;
            if let Some(c) = integer(system, nodes, sz)? {
                self.set_ptr_len_const(ptr, c);
            } else if let Some(s) = symbol(system, nodes, sz)?
                && let Some(v) = self.find_var(&s)
            {
                self.set_ptr_len_var(ptr, v);
            }
        }
        Ok(())
    }

    fn walk(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        oct: &mut Octagon,
        node: u32,
        depth: u32,
    ) -> Result<(), Error> {
        if node == NO_NODE || depth > 128 || oct.is_bottom() {
            return Ok(());
        }
        let h = match head(system, nodes, node)? {
            Some(h) => h,
            None => return Ok(()),
        };
        let w = h.get();
        if w == b"addr-of" {
            let arg = child(system, nodes, node, 1)?;
            if arg != NO_NODE
                && let Some(ah) = head(system, nodes, arg)?
                && ah.get() == b"index"
            {
                let p = child(system, nodes, arg, 1)?;
                let idx = child(system, nodes, arg, 2)?;
                self.walk(system, nodes, oct, p, depth + 1)?;
                return self.walk(system, nodes, oct, idx, depth + 1);
            }
            return self.walk(system, nodes, oct, arg, depth + 1);
        }
        if w == b"index" {
            let p = child(system, nodes, node, 1)?;
            let idx = child(system, nodes, node, 2)?;
            self.walk(system, nodes, oct, idx, depth + 1)?;
            return self.check_index(system, nodes, oct, node, p, idx);
        }
        if w == b"let" {
            let bindings = child(system, nodes, node, 1)?;
            if is_vector(system, nodes, bindings)? {
                let mut b = get(system, nodes, bindings)?.first;
                while b != NO_NODE {
                    let (bn, _) = binding_name(system, nodes, b)?;
                    let val = next(system, nodes, b)?;
                    if val == NO_NODE {
                        break;
                    }
                    self.walk(system, nodes, oct, val, depth + 1)?;
                    if let Some(vname) = symbol(system, nodes, bn)? {
                        if let Some(v) = self.find_var(&vname) {
                            match self.parse_linear(system, nodes, val)? {
                                Some((Some(vy), cy)) => {
                                    oct.assign_var_plus(v, vy, cy, self.max_steps);
                                }
                                Some((None, c)) => oct.assign_const(v, c),
                                None => oct.forget(v),
                            }
                            if self.nonneg[v] {
                                oct.add_ge_const(v, 0);
                            }
                        } else {
                            self.note_ptr_alloc(system, nodes, vname, val)?;
                        }
                    }
                    b = next(system, nodes, val)?;
                }
            }
            let mut body = next(system, nodes, bindings)?;
            while body != NO_NODE {
                self.walk(system, nodes, oct, body, depth + 1)?;
                body = next(system, nodes, body)?;
            }
            return Ok(());
        }
        if w == b"set!" {
            let target = child(system, nodes, node, 1)?;
            let val = child(system, nodes, node, 2)?;
            self.walk(system, nodes, oct, val, depth + 1)?;
            if let Some(th) = head(system, nodes, target)?
                && th.is(b"index")
            {
                let p = child(system, nodes, target, 1)?;
                let idx = child(system, nodes, target, 2)?;
                self.walk(system, nodes, oct, idx, depth + 1)?;
                return self.check_index(system, nodes, oct, target, p, idx);
            }
            if let Some(vname) = symbol(system, nodes, target)?
                && let Some(v) = self.find_var(&vname)
            {
                match self.parse_linear(system, nodes, val)? {
                    Some((Some(vy), cy)) => oct.assign_var_plus(v, vy, cy, self.max_steps),
                    Some((None, c)) => oct.assign_const(v, c),
                    None => oct.forget(v),
                }
                if self.nonneg[v] {
                    oct.add_ge_const(v, 0);
                }
            }
            return Ok(());
        }
        if w == b"if" {
            let cond = child(system, nodes, node, 1)?;
            let then_b = child(system, nodes, node, 2)?;
            let else_b = child(system, nodes, node, 3)?;
            self.walk(system, nodes, oct, cond, depth + 1)?;
            let mut t_oct = match oct.clone_oct() {
                Some(o) => o,
                None => return Ok(()),
            };
            let mut e_oct = match oct.clone_oct() {
                Some(o) => o,
                None => {
                    t_oct.finish();
                    return Ok(());
                }
            };
            self.assume_cond(system, nodes, &mut t_oct, cond, true)?;
            self.walk(system, nodes, &mut t_oct, then_b, depth + 1)?;
            self.assume_cond(system, nodes, &mut e_oct, cond, false)?;
            if else_b != NO_NODE {
                self.walk(system, nodes, &mut e_oct, else_b, depth + 1)?;
            }
            t_oct.join(&mut e_oct, self.max_steps);
            e_oct.finish();
            oct.finish();
            *oct = t_oct;
            return Ok(());
        }
        if w == b"when" {
            let cond = child(system, nodes, node, 1)?;
            self.walk(system, nodes, oct, cond, depth + 1)?;
            let mut t_oct = match oct.clone_oct() {
                Some(o) => o,
                None => return Ok(()),
            };
            let mut e_oct = match oct.clone_oct() {
                Some(o) => o,
                None => {
                    t_oct.finish();
                    return Ok(());
                }
            };
            self.assume_cond(system, nodes, &mut t_oct, cond, true)?;
            let mut body = next(system, nodes, cond)?;
            while body != NO_NODE {
                self.walk(system, nodes, &mut t_oct, body, depth + 1)?;
                body = next(system, nodes, body)?;
            }
            self.assume_cond(system, nodes, &mut e_oct, cond, false)?;
            t_oct.join(&mut e_oct, self.max_steps);
            e_oct.finish();
            oct.finish();
            *oct = t_oct;
            return Ok(());
        }
        if w == b"while" {
            let cond = child(system, nodes, node, 1)?;
            // Sound widening loop invariant + body verification.
            let mut inv = match oct.clone_oct() {
                Some(o) => o,
                None => return Ok(()),
            };
            let mut round = 0u32;
            while round < 4 {
                let mut iter_oct = match inv.clone_oct() {
                    Some(o) => o,
                    None => break,
                };
                self.assume_cond(system, nodes, &mut iter_oct, cond, true)?;
                let mut body = next(system, nodes, cond)?;
                let saved_res = self.result_count;
                while body != NO_NODE {
                    self.walk(system, nodes, &mut iter_oct, body, depth + 1)?;
                    body = next(system, nodes, body)?;
                }
                self.result_count = saved_res;
                inv.widen(&mut iter_oct, self.max_steps);
                iter_oct.finish();
                round += 1;
            }
            // Final body check under converged loop invariant.
            let mut body_oct = match inv.clone_oct() {
                Some(o) => o,
                None => {
                    inv.finish();
                    return Ok(());
                }
            };
            self.assume_cond(system, nodes, &mut body_oct, cond, true)?;
            let mut body = next(system, nodes, cond)?;
            while body != NO_NODE {
                self.walk(system, nodes, &mut body_oct, body, depth + 1)?;
                body = next(system, nodes, body)?;
            }
            body_oct.finish();
            // After loop exit: invariant /\ !cond.
            self.assume_cond(system, nodes, &mut inv, cond, false)?;
            oct.finish();
            *oct = inv;
            return Ok(());
        }
        let mut c = child(system, nodes, node, 1)?;
        while c != NO_NODE {
            self.walk(system, nodes, oct, c, depth + 1)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    pub fn lookup_verdict(&self, sp: Span) -> Option<OctVerdict> {
        let mut i = 0;
        while i < self.result_count {
            if self.results[i].span == sp {
                return Some(self.results[i].verdict);
            }
            i += 1;
        }
        None
    }
}
