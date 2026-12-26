// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Interprocedural Steensgaard (O(n alpha(n))) + Andersen (O(n^3) worklist)
//! points-to alias analysis powered by `cap_common::window::{HashIndex, Worklist}`,
//! paired with Polonius-style CFG loan-invalidation temporal-limit isolation over
//! raw unannotated CAP LISP pointers (`RETRO-021`, `INF-012`, `INF-TST-006`,
//! `OPTC-009`).
//!
//! Explicitly excludes software CETS Lock-and-Key instrumentation (`RETRO-022` /
//! `OPTC-006` out of scope): relies on static temporal-limit isolation and
//! hardware CHERIoT revocation (`:enforced-by :hardware-cheriot`).

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::system::system::System;
use cap_common::text::field::Field;
use cap_common::window::arena::Arena;
use cap_common::window::hash_index::{HashIndex, hash_bytes};
use cap_common::window::worklist::Worklist;

use crate::error::{Error, window};
use crate::safety::{EnforcedBy, Enforcement, Safety};
use crate::source::{binding_name, child, get, head, is_map, is_vector, next, span, symbol};
use crate::text::Name;

pub const DEFAULT_ANDERSEN_STEPS: u32 = 50_000;
pub const DEFAULT_POLONIUS_STEPS: u32 = 16_384;

/// Number of 64-bit bitset words per points-to set (8 * 64 = 512 distinct allocation sites).
pub const PTS_WORDS: usize = 8;
pub const MAX_PTS_SITES: u32 = (PTS_WORDS * 64) as u32;
pub const DEREF_FIELD_ID: u32 = 0;

const EDGE_COPY: u8 = 1;
const EDGE_LOAD: u8 = 2;
const EDGE_STORE: u8 = 3;

const EDGE_REC_SIZE: usize = 16; // kind(1), pad(3), a(4), b(4), field(4)

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PointsToStatus {
    Solved,
    BudgetExceeded,
}

/// Near-linear O(n alpha(n)) Steensgaard union-find prefilter backed by `Arena`.
pub struct Steensgaard {
    parent: Option<Arena>,
    rank: Option<Arena>,
    count: u32,
}

impl Steensgaard {
    pub fn new(initial_vars: usize) -> Option<Steensgaard> {
        let cap = if initial_vars < 64 { 64 } else { initial_vars };
        let parent = Arena::new(4, cap)?;
        let rank = match Arena::new(1, cap) {
            Some(r) => r,
            None => {
                let mut p = parent;
                p.free();
                return None;
            }
        };
        Some(Steensgaard {
            parent: Some(parent),
            rank: Some(rank),
            count: 0,
        })
    }

    pub fn finish(&mut self) {
        if let Some(a) = &mut self.parent {
            a.free();
        }
        self.parent = None;
        if let Some(a) = &mut self.rank {
            a.free();
        }
        self.rank = None;
        self.count = 0;
    }

    pub fn ensure(&mut self, id: u32) -> bool {
        while self.count <= id {
            let mut b = [0u8; 4];
            Field::put32(&mut b, 0, self.count);
            let ok_p = match &mut self.parent {
                Some(a) => a.push(&b).is_some(),
                None => false,
            };
            let ok_r = match &mut self.rank {
                Some(a) => a.push(&[0u8]).is_some(),
                None => false,
            };
            if !ok_p || !ok_r {
                return false;
            }
            self.count += 1;
        }
        true
    }

    fn get_parent(&self, x: u32) -> u32 {
        let a = match &self.parent {
            Some(a) => a,
            None => return x,
        };
        let mut b = [0u8; 4];
        if a.get(x as usize, &mut b) {
            Field::get32(&b, 0)
        } else {
            x
        }
    }

    fn set_parent(&self, x: u32, p: u32) {
        if let Some(a) = &self.parent {
            let mut b = [0u8; 4];
            Field::put32(&mut b, 0, p);
            let _ = a.set(x as usize, &b);
        }
    }

    fn get_rank(&self, x: u32) -> u8 {
        let a = match &self.rank {
            Some(a) => a,
            None => return 0,
        };
        let mut b = [0u8; 1];
        if a.get(x as usize, &mut b) { b[0] } else { 0 }
    }

    fn set_rank(&self, x: u32, r: u8) {
        if let Some(a) = &self.rank {
            let _ = a.set(x as usize, &[r]);
        }
    }

    pub fn find(&mut self, x: u32) -> u32 {
        if x >= self.count {
            return x;
        }
        let mut root = x;
        loop {
            let p = self.get_parent(root);
            if p == root {
                break;
            }
            root = p;
        }
        let mut cur = x;
        while cur != root {
            let next_p = self.get_parent(cur);
            self.set_parent(cur, root);
            cur = next_p;
        }
        root
    }

    pub fn union(&mut self, a: u32, b: u32) {
        if !self.ensure(a) || !self.ensure(b) {
            return;
        }
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb {
            return;
        }
        let rka = self.get_rank(ra);
        let rkb = self.get_rank(rb);
        if rka < rkb {
            self.set_parent(ra, rb);
        } else if rka > rkb {
            self.set_parent(rb, ra);
        } else {
            self.set_parent(rb, ra);
            self.set_rank(ra, rka.saturating_add(1));
        }
    }

    pub fn same_class(&mut self, a: u32, b: u32) -> bool {
        if a >= self.count || b >= self.count {
            return false;
        }
        self.find(a) == self.find(b)
    }
}

/// Interprocedural Steensgaard + Andersen points-to solver scaling beyond 64 locals / 32 sites.
pub struct PointsTo {
    steensgaard: Steensgaard,
    pts: Option<Arena>, // PTS_WORDS * 8 bytes per variable
    edges: Option<Arena>,
    field_vars: HashIndex, // (key_hash = obj_id, tag = field_id) -> synthetic field var_id
    var_count: u32,
    site_count: u32,
    edge_count: usize,
    pub steps: u32,
    pub status: PointsToStatus,
    pages: u32,
    dir: [u8; 512],
    dir_len: usize,
}

impl PointsTo {
    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Result<PointsTo, Error> {
        let mut steensgaard = match Steensgaard::new(256) {
            Some(s) => s,
            None => return Err(Error::Limit(b"points-to arena capacity exceeded")),
        };
        let mut pts = match Arena::new(PTS_WORDS * 8, 256) {
            Some(a) => a,
            None => {
                steensgaard.finish();
                return Err(Error::Limit(b"points-to arena capacity exceeded"));
            }
        };
        let mut edges = match Arena::new(EDGE_REC_SIZE, 256) {
            Some(a) => a,
            None => {
                pts.free();
                steensgaard.finish();
                return Err(Error::Limit(b"points-to arena capacity exceeded"));
            }
        };
        let field_vars = match HashIndex::new(system, directory, pages) {
            Ok(h) => h,
            Err(e) => {
                edges.free();
                pts.free();
                steensgaard.finish();
                return Err(window(e));
            }
        };
        let mut dir = [0u8; 512];
        let dir_len = if directory.len() > 512 {
            512
        } else {
            directory.len()
        };
        dir[..dir_len].copy_from_slice(&directory[..dir_len]);
        Ok(PointsTo {
            steensgaard,
            pts: Some(pts),
            edges: Some(edges),
            field_vars,
            var_count: 0,
            site_count: 0,
            edge_count: 0,
            steps: 0,
            status: PointsToStatus::Solved,
            pages,
            dir,
            dir_len,
        })
    }

    pub fn finish(&mut self, system: &mut System) {
        self.steensgaard.finish();
        if let Some(a) = &mut self.pts {
            a.free();
        }
        self.pts = None;
        if let Some(a) = &mut self.edges {
            a.free();
        }
        self.edges = None;
        self.field_vars.finish(system);
    }

    pub fn new_var(&mut self) -> Result<u32, Error> {
        let id = self.var_count;
        let zeros = [0u8; PTS_WORDS * 8];
        let pushed = match &mut self.pts {
            Some(a) => a.push(&zeros).is_some(),
            None => false,
        };
        if !pushed || !self.steensgaard.ensure(id) {
            return Err(Error::Limit(b"points-to arena capacity exceeded"));
        }
        self.var_count += 1;
        Ok(id)
    }

    pub fn new_site(&mut self) -> u32 {
        let id = self.site_count;
        if self.site_count < MAX_PTS_SITES {
            self.site_count += 1;
        }
        id
    }

    pub fn var_count(&self) -> u32 {
        self.var_count
    }

    pub fn site_count(&self) -> u32 {
        self.site_count
    }

    fn get_pts(&self, var: u32) -> [u64; PTS_WORDS] {
        let mut out = [0u64; PTS_WORDS];
        let a = match &self.pts {
            Some(a) => a,
            None => return out,
        };
        let mut buf = [0u8; PTS_WORDS * 8];
        if a.get(var as usize, &mut buf) {
            let mut w = 0;
            while w < PTS_WORDS {
                out[w] = Field::get64(&buf, w * 8);
                w += 1;
            }
        }
        out
    }

    fn set_pts(&self, var: u32, bits: &[u64; PTS_WORDS]) {
        if let Some(a) = &self.pts {
            let mut buf = [0u8; PTS_WORDS * 8];
            let mut w = 0;
            while w < PTS_WORDS {
                Field::put64(&mut buf, w * 8, bits[w]);
                w += 1;
            }
            let _ = a.set(var as usize, &buf);
        }
    }

    fn add_site_bit(&self, var: u32, site: u32) -> bool {
        if site >= MAX_PTS_SITES {
            return false;
        }
        let mut bits = self.get_pts(var);
        let word = (site / 64) as usize;
        let mask = 1u64 << (site % 64);
        if bits[word] & mask != 0 {
            return false;
        }
        bits[word] |= mask;
        self.set_pts(var, &bits);
        true
    }

    fn union_pts(&self, dst: u32, src: u32) -> bool {
        if dst == src {
            return false;
        }
        let mut d = self.get_pts(dst);
        let s = self.get_pts(src);
        let mut changed = false;
        let mut w = 0;
        while w < PTS_WORDS {
            let merged = d[w] | s[w];
            if merged != d[w] {
                d[w] = merged;
                changed = true;
            }
            w += 1;
        }
        if changed {
            self.set_pts(dst, &d);
        }
        changed
    }

    fn push_edge(&mut self, kind: u8, a: u32, b: u32, field: u32) -> Result<(), Error> {
        let mut rec = [0u8; EDGE_REC_SIZE];
        rec[0] = kind;
        Field::put32(&mut rec, 4, a);
        Field::put32(&mut rec, 8, b);
        Field::put32(&mut rec, 12, field);
        let ok = match &mut self.edges {
            Some(ar) => ar.push(&rec).is_some(),
            None => false,
        };
        if !ok {
            return Err(Error::Limit(b"points-to arena capacity exceeded"));
        }
        self.edge_count += 1;
        Ok(())
    }

    fn get_edge(&self, idx: usize) -> (u8, u32, u32, u32) {
        let mut rec = [0u8; EDGE_REC_SIZE];
        if let Some(ar) = &self.edges
            && ar.get(idx, &mut rec)
        {
            return (
                rec[0],
                Field::get32(&rec, 4),
                Field::get32(&rec, 8),
                Field::get32(&rec, 12),
            );
        }
        (0, 0, 0, 0)
    }

    fn field_var(&mut self, system: &mut System, obj_site: u32, field: u32) -> Result<u32, Error> {
        let kh = cap_common::window::hash_index::hash_u32(obj_site);
        let tag = ((obj_site as u64) << 32) | (field as u64);
        match self.field_vars.get(system, kh, tag) {
            Ok(Some(v)) => Ok(v as u32),
            Ok(None) => {
                let v = self.new_var()?;
                if let Err(e) = self.field_vars.insert(system, kh, tag, v as u64) {
                    return Err(window(e));
                }
                Ok(v)
            }
            Err(e) => Err(window(e)),
        }
    }

    /// `dst = &site` (fresh allocation or address-of).
    pub fn add_alloc(&mut self, dst: u32, site: u32) {
        let _ = self.add_site_bit(dst, site);
    }

    /// `dst = src` (pointer copy, parameter passing, or return transfer).
    pub fn add_copy(&mut self, dst: u32, src: u32) -> Result<(), Error> {
        self.steensgaard.union(dst, src);
        self.push_edge(EDGE_COPY, src, dst, 0)
    }

    /// `dst = (*base).field` (use `DEREF_FIELD_ID` for `**p` double indirection).
    pub fn add_load(&mut self, dst: u32, base: u32, field: u32) -> Result<(), Error> {
        self.steensgaard.union(dst, base);
        self.push_edge(EDGE_LOAD, base, dst, field)
    }

    /// `(*base).field = src` (use `DEREF_FIELD_ID` for `*pp = src`).
    pub fn add_store(&mut self, base: u32, field: u32, src: u32) -> Result<(), Error> {
        self.steensgaard.union(base, src);
        self.push_edge(EDGE_STORE, base, src, field)
    }

    /// Run Andersen inclusion worklist using `cap_common::window::Worklist`, strictly
    /// bounded by `max_steps`. Falls back fail-closed (`BudgetExceeded`) on timeout.
    pub fn solve(&mut self, system: &mut System, max_steps: u32) -> Result<PointsToStatus, Error> {
        let dir = &self.dir[..self.dir_len];
        let mut cur_wave = match Worklist::new(system, dir, self.pages) {
            Ok(w) => w,
            Err(e) => return Err(window(e)),
        };
        let mut next_wave = match Worklist::new(system, dir, self.pages) {
            Ok(w) => w,
            Err(e) => {
                cur_wave.finish(system);
                return Err(window(e));
            }
        };

        // Seed worklist with every variable that currently holds at least one site.
        let mut v = 0u32;
        while v < self.var_count {
            let bits = self.get_pts(v);
            let mut non_empty = false;
            let mut w = 0;
            while w < PTS_WORDS {
                if bits[w] != 0 {
                    non_empty = true;
                    break;
                }
                w += 1;
            }
            if non_empty && let Err(e) = cur_wave.push_if_new(system, v) {
                cur_wave.finish(system);
                next_wave.finish(system);
                return Err(window(e));
            }
            v += 1;
        }

        self.steps = 0;
        self.status = PointsToStatus::Solved;

        while !cur_wave.is_empty() {
            while let Some(var) = match cur_wave.pop(system) {
                Ok(v) => v,
                Err(e) => {
                    cur_wave.finish(system);
                    next_wave.finish(system);
                    return Err(window(e));
                }
            } {
                let mut e_idx = 0usize;
                let total_edges = self.edge_count;
                while e_idx < total_edges {
                    self.steps = self.steps.saturating_add(1);
                    if self.steps > max_steps {
                        self.status = PointsToStatus::BudgetExceeded;
                        cur_wave.finish(system);
                        next_wave.finish(system);
                        return Ok(PointsToStatus::BudgetExceeded);
                    }
                    let (kind, a, b, field) = self.get_edge(e_idx);
                    e_idx += 1;
                    if a != var {
                        continue;
                    }
                    if kind == EDGE_COPY {
                        if self.union_pts(b, a)
                            && let Err(e) = next_wave.push_if_new(system, b)
                        {
                            cur_wave.finish(system);
                            next_wave.finish(system);
                            return Err(window(e));
                        }
                    } else if kind == EDGE_LOAD || kind == EDGE_STORE {
                        // For every site o in pts(base = a): connect o.field <-> b.
                        let bits = self.get_pts(a);
                        let mut w = 0;
                        while w < PTS_WORDS {
                            let mut word = bits[w];
                            while word != 0 {
                                let tz = word.trailing_zeros();
                                word &= word - 1;
                                let site = (w as u32) * 64 + tz;
                                let fv = match self.field_var(system, site, field) {
                                    Ok(fv) => fv,
                                    Err(e) => {
                                        cur_wave.finish(system);
                                        next_wave.finish(system);
                                        return Err(e);
                                    }
                                };
                                self.steensgaard.union(fv, b);
                                let (src, dst) = if kind == EDGE_LOAD { (fv, b) } else { (b, fv) };
                                if self.union_pts(dst, src)
                                    && let Err(e) = next_wave.push_if_new(system, dst)
                                {
                                    cur_wave.finish(system);
                                    next_wave.finish(system);
                                    return Err(window(e));
                                }
                                // Persist materialized copy edge for future waves.
                                if let Err(e) = self.push_edge(EDGE_COPY, src, dst, 0) {
                                    cur_wave.finish(system);
                                    next_wave.finish(system);
                                    return Err(e);
                                }
                                if kind == EDGE_STORE
                                    && let Err(e) = next_wave.push_if_new(system, fv)
                                {
                                    cur_wave.finish(system);
                                    next_wave.finish(system);
                                    return Err(window(e));
                                }
                            }
                            w += 1;
                        }
                    }
                }
            }
            if let Err(e) = cur_wave.clear(system) {
                cur_wave.finish(system);
                next_wave.finish(system);
                return Err(window(e));
            }
            (cur_wave, next_wave) = (next_wave, cur_wave);
        }

        cur_wave.finish(system);
        next_wave.finish(system);
        Ok(PointsToStatus::Solved)
    }

    /// Steensgaard O(alpha(n)) prefilter -> Andersen pts intersection.
    /// Fail-closed: returns `true` when solver hit its step cap.
    pub fn may_alias(&mut self, a: u32, b: u32) -> bool {
        if self.status == PointsToStatus::BudgetExceeded {
            return true;
        }
        if a == b {
            return true;
        }
        if !self.steensgaard.same_class(a, b) {
            return false;
        }
        let pa = self.get_pts(a);
        let pb = self.get_pts(b);
        let mut w = 0;
        while w < PTS_WORDS {
            if pa[w] & pb[w] != 0 {
                return true;
            }
            w += 1;
        }
        false
    }

    pub fn points_to_site(&self, var: u32, site: u32) -> bool {
        if site >= MAX_PTS_SITES {
            return false;
        }
        let bits = self.get_pts(var);
        bits[(site / 64) as usize] & (1u64 << (site % 64)) != 0
    }
}

pub const MAX_CFG_NODES: usize = 128;
pub const MAX_CFG_EDGES: usize = 256;
pub const MAX_POL_LOANS: usize = 64;
pub const MAX_CONFLICTS: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PoloniusStatus {
    Complete,
    BudgetExceeded,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TemporalFallback {
    SharedOrClone,
    HardwareCheriot,
}

impl TemporalFallback {
    pub fn recommendation(self) -> &'static [u8] {
        match self {
            TemporalFallback::HardwareCheriot => {
                b"hardware CHERIoT revocation (:enforced-by :hardware-cheriot)"
            }
            TemporalFallback::SharedOrClone => {
                b"use shared ownership (Rc/Arc), explicit clone, or restructure lifetime"
            }
        }
    }

    pub fn enforced_by(self) -> EnforcedBy {
        match self {
            TemporalFallback::HardwareCheriot => EnforcedBy::HardwareCheriot,
            TemporalFallback::SharedOrClone => EnforcedBy::None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TemporalConflict {
    pub loan: u16,
    pub invalidated_at_node: u32,
    pub live_use_node: u32,
    pub invalidated_span: Span,
    pub use_span: Span,
    pub alias_var: Name,
    pub fallback: TemporalFallback,
}

/// Polonius-style CFG loan-invalidation analyzer over unannotated raw CAP LISP pointers.
/// Computes `loan_live_at(loan, point)` across CFG edges and reports exact
/// `(invalidated_at_node, live_use_node)` conflict pairs.
pub struct PoloniusCfg {
    pub node_count: usize,
    pub node_spans: [Span; MAX_CFG_NODES],
    edges: [(u32, u32); MAX_CFG_EDGES],
    edge_count: usize,
    /// Per CFG point: bitmask of origins live on entry (`origin_live_on_entry`).
    origin_live: [u64; MAX_CFG_NODES],
    /// Per CFG point: bitmask of loans invalidated at that point (`loan_invalidated_at`).
    loan_invalidated: [u64; MAX_CFG_NODES],
    /// Per origin (0..64): bitmask of loans contained in that origin (`loan_issued_at` + `subset`).
    origin_loans: [u64; 64],
    /// Per origin: variable name for diagnostics.
    origin_names: [Name; 64],
    /// Per origin: last CFG point where origin is used.
    origin_last_use: [u32; 64],
    pub origin_count: usize,
    pub loan_count: usize,
    subset_edges: [(u8, u8); 128],
    subset_count: usize,
    pub conflicts: [TemporalConflict; MAX_CONFLICTS],
    pub conflict_count: usize,
    pub status: PoloniusStatus,
    pub steps: u32,
}

impl PoloniusCfg {
    pub fn new() -> PoloniusCfg {
        let zero_span = Span::new(0, Position::new(), 0);
        PoloniusCfg {
            node_count: 0,
            node_spans: [zero_span; MAX_CFG_NODES],
            edges: [(0, 0); MAX_CFG_EDGES],
            edge_count: 0,
            origin_live: [0; MAX_CFG_NODES],
            loan_invalidated: [0; MAX_CFG_NODES],
            origin_loans: [0; 64],
            origin_names: [Name::new(); 64],
            origin_last_use: [0; 64],
            origin_count: 0,
            loan_count: 0,
            subset_edges: [(0, 0); 128],
            subset_count: 0,
            conflicts: [TemporalConflict {
                loan: 0,
                invalidated_at_node: 0,
                live_use_node: 0,
                invalidated_span: zero_span,
                use_span: zero_span,
                alias_var: Name::new(),
                fallback: TemporalFallback::SharedOrClone,
            }; MAX_CONFLICTS],
            conflict_count: 0,
            status: PoloniusStatus::Complete,
            steps: 0,
        }
    }

    pub fn add_node(&mut self, sp: Span) -> u32 {
        if self.node_count >= MAX_CFG_NODES {
            return (MAX_CFG_NODES - 1) as u32;
        }
        let id = self.node_count as u32;
        self.node_spans[self.node_count] = sp;
        self.node_count += 1;
        id
    }

    pub fn add_edge(&mut self, from: u32, to: u32) {
        if self.edge_count < MAX_CFG_EDGES {
            self.edges[self.edge_count] = (from, to);
            self.edge_count += 1;
        }
    }

    pub fn add_origin(&mut self, name: Name) -> u8 {
        let mut i = 0;
        while i < self.origin_count {
            if self.origin_names[i] == name {
                return i as u8;
            }
            i += 1;
        }
        if self.origin_count >= 64 {
            return 63;
        }
        let id = self.origin_count;
        self.origin_names[id] = name;
        self.origin_count += 1;
        id as u8
    }

    pub fn new_loan(&mut self) -> u8 {
        let id = if self.loan_count < MAX_POL_LOANS {
            let l = self.loan_count;
            self.loan_count += 1;
            l
        } else {
            MAX_POL_LOANS - 1
        };
        id as u8
    }

    pub fn issue_loan(&mut self, origin: u8, loan: u8) {
        if (origin as usize) < 64 && (loan as usize) < 64 {
            self.origin_loans[origin as usize] |= 1u64 << loan;
        }
    }

    pub fn add_subset(&mut self, from_origin: u8, to_origin: u8) {
        if self.subset_count < 128 {
            self.subset_edges[self.subset_count] = (from_origin, to_origin);
            self.subset_count += 1;
        }
    }

    pub fn mark_origin_use(&mut self, origin: u8, point: u32) {
        if (origin as usize) < 64 && (point as usize) < MAX_CFG_NODES {
            self.origin_live[point as usize] |= 1u64 << origin;
            if point > self.origin_last_use[origin as usize] {
                self.origin_last_use[origin as usize] = point;
            }
        }
    }

    pub fn invalidate_loan_at(&mut self, loan: u8, point: u32) {
        if (loan as usize) < 64 && (point as usize) < MAX_CFG_NODES {
            self.loan_invalidated[point as usize] |= 1u64 << loan;
        }
    }

    /// Run bounded Polonius fixpoint:
    /// 1. Propagate `subset(o1, o2)` transitively into `origin_loans`.
    /// 2. Backward-propagate `origin_live_on_entry` along CFG edges.
    /// 3. For every CFG point `p` with `loan_invalidated_at(L, p)`:
    ///    check if any successor/current point keeps an origin `O` live containing `L`
    ///    and record the exact `(invalidated_at_node = p, live_use_node = last_use[O])` conflict!
    pub fn solve(&mut self, enforcement: Enforcement, max_steps: u32) -> PoloniusStatus {
        let fallback = if enforcement.of(Safety::Temporal) == EnforcedBy::HardwareCheriot {
            TemporalFallback::HardwareCheriot
        } else {
            TemporalFallback::SharedOrClone
        };

        self.steps = 0;
        self.status = PoloniusStatus::Complete;
        self.conflict_count = 0;

        // 1. Subset closure over origin_loans.
        let mut changed = true;
        while changed {
            changed = false;
            let mut i = 0;
            while i < self.subset_count {
                self.steps = self.steps.saturating_add(1);
                if self.steps > max_steps {
                    self.status = PoloniusStatus::BudgetExceeded;
                    return self.status;
                }
                let (a, b) = self.subset_edges[i];
                let merged = self.origin_loans[b as usize] | self.origin_loans[a as usize];
                if merged != self.origin_loans[b as usize] {
                    self.origin_loans[b as usize] = merged;
                    changed = true;
                }
                i += 1;
            }
        }

        // 2. Backward liveness propagation of `origin_live_on_entry` over CFG edges.
        // An origin is live on entry to `u` if used at `u` or live on entry to any successor `v`
        // (unless `u` is strictly before the origin's issue; conservative backward reachability
        // combined with `origin_last_use` localizes exact downstream use).
        let mut live_after = self.origin_live;
        let mut lchanged = true;
        while lchanged {
            lchanged = false;
            let mut e = 0;
            while e < self.edge_count {
                self.steps = self.steps.saturating_add(1);
                if self.steps > max_steps {
                    self.status = PoloniusStatus::BudgetExceeded;
                    return self.status;
                }
                let (u, v) = self.edges[e];
                if (u as usize) < self.node_count && (v as usize) < self.node_count {
                    let merged = live_after[u as usize] | live_after[v as usize];
                    if merged != live_after[u as usize] {
                        live_after[u as usize] = merged;
                        lchanged = true;
                    }
                }
                e += 1;
            }
        }

        // 3. Emit exact temporal-limit CFG conflict nodes.
        let mut p = 0usize;
        while p < self.node_count {
            let inv = self.loan_invalidated[p];
            if inv != 0 {
                // Collect origins live on any outgoing successor of `p`.
                let mut succ_live = 0u64;
                let mut e = 0;
                while e < self.edge_count {
                    if self.edges[e].0 as usize == p && (self.edges[e].1 as usize) < self.node_count
                    {
                        succ_live |= live_after[self.edges[e].1 as usize];
                    }
                    e += 1;
                }
                let mut o = 0usize;
                while o < self.origin_count {
                    if succ_live & (1u64 << o) != 0 {
                        let clash = inv & self.origin_loans[o];
                        if clash != 0 && self.conflict_count < MAX_CONFLICTS {
                            let loan = clash.trailing_zeros() as u16;
                            let use_node = self.origin_last_use[o];
                            let use_sp = if (use_node as usize) < self.node_count {
                                self.node_spans[use_node as usize]
                            } else {
                                self.node_spans[p]
                            };
                            self.conflicts[self.conflict_count] = TemporalConflict {
                                loan,
                                invalidated_at_node: p as u32,
                                live_use_node: use_node,
                                invalidated_span: self.node_spans[p],
                                use_span: use_sp,
                                alias_var: self.origin_names[o],
                                fallback,
                            };
                            self.conflict_count += 1;
                        }
                    }
                    o += 1;
                }
            }
            p += 1;
        }
        PoloniusStatus::Complete
    }

    /// Build and solve a Polonius CFG directly from a canonical CAP LISP `(defn ...)` on `Nodes`.
    pub fn analyse_function(
        system: &mut System,
        nodes: &mut Nodes,
        enforcement: Enforcement,
        max_steps: u32,
    ) -> Result<PoloniusCfg, Error> {
        let mut cfg = PoloniusCfg::new();
        let is_defn = match head(system, nodes, 0)? {
            Some(h) => h.is(b"defn"),
            None => false,
        };
        if !is_defn {
            return Ok(cfg);
        }
        let name_node = child(system, nodes, 0, 1)?;
        let mut at = next(system, nodes, name_node)?;
        if is_map(system, nodes, at)? {
            at = next(system, nodes, at)?;
        }
        let ret_node = next(system, nodes, at)?;
        let first_body = if ret_node != NO_NODE {
            next(system, nodes, ret_node)?
        } else {
            NO_NODE
        };

        let entry = cfg.add_node(span(system, nodes, 0)?);
        let mut prev_node = entry;
        let mut cur = first_body;
        while cur != NO_NODE {
            prev_node = cfg.build_stmt(system, nodes, cur, prev_node, 0)?;
            cur = next(system, nodes, cur)?;
        }
        cfg.solve(enforcement, max_steps);
        Ok(cfg)
    }

    fn is_alloc_expr(system: &mut System, nodes: &mut Nodes, expr: u32) -> Result<bool, Error> {
        let mut cur = expr;
        if let Some(h) = head(system, nodes, cur)?
            && h.is(b"the")
        {
            cur = child(system, nodes, cur, 2)?;
        }
        if let Some(h) = head(system, nodes, cur)? {
            let w = h.get();
            return Ok(w == b"c/malloc" || w == b"malloc" || w == b"c/calloc" || w == b"alloc");
        }
        Ok(false)
    }

    fn note_uses(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: u32,
        cfg_pt: u32,
        depth: u32,
    ) -> Result<(), Error> {
        if node == NO_NODE || depth > 64 {
            return Ok(());
        }
        if let Some(s) = symbol(system, nodes, node)? {
            let mut i = 0;
            while i < self.origin_count {
                if self.origin_names[i] == s {
                    self.mark_origin_use(i as u8, cfg_pt);
                }
                i += 1;
            }
            return Ok(());
        }
        let n = get(system, nodes, node)?;
        let mut c = n.first;
        while c != NO_NODE {
            self.note_uses(system, nodes, c, cfg_pt, depth + 1)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    fn build_stmt(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: u32,
        prev: u32,
        depth: u32,
    ) -> Result<u32, Error> {
        if node == NO_NODE || depth > 64 {
            return Ok(prev);
        }
        let h = match head(system, nodes, node)? {
            Some(h) => h,
            None => {
                let pt = self.add_node(span(system, nodes, node)?);
                self.add_edge(prev, pt);
                self.note_uses(system, nodes, node, pt, 0)?;
                return Ok(pt);
            }
        };
        let w = h.get();
        if w == b"let" {
            let mut cur_pt = prev;
            let bindings = child(system, nodes, node, 1)?;
            if is_vector(system, nodes, bindings)? {
                let mut b = get(system, nodes, bindings)?.first;
                while b != NO_NODE {
                    let (bn, _) = binding_name(system, nodes, b)?;
                    let val = next(system, nodes, b)?;
                    if val == NO_NODE {
                        break;
                    }
                    let pt = self.add_node(span(system, nodes, val)?);
                    self.add_edge(cur_pt, pt);
                    if let Some(vname) = symbol(system, nodes, bn)? {
                        if Self::is_alloc_expr(system, nodes, val)? {
                            let o = self.add_origin(vname);
                            let l = self.new_loan();
                            self.issue_loan(o, l);
                        } else if let Some(src) = symbol(system, nodes, val)? {
                            let o_src = self.add_origin(src);
                            let o_dst = self.add_origin(vname);
                            self.add_subset(o_src, o_dst);
                            self.mark_origin_use(o_src, pt);
                        } else if let Some(vh) = head(system, nodes, val)?
                            && (vh.is(b"borrow")
                                || vh.is(b"borrow-mut")
                                || vh.is(b"addr-of")
                                || vh.is(b"subslice")
                                || vh.is(b"field"))
                        {
                            let arg = child(system, nodes, val, 1)?;
                            let base = match head(system, nodes, arg)? {
                                Some(ah) if ah.is(b"deref") => child(system, nodes, arg, 1)?,
                                _ => arg,
                            };
                            if let Some(src) = symbol(system, nodes, base)? {
                                let o_src = self.add_origin(src);
                                let o_dst = self.add_origin(vname);
                                self.add_subset(o_src, o_dst);
                                self.mark_origin_use(o_src, pt);
                            }
                        } else {
                            self.note_uses(system, nodes, val, pt, 0)?;
                        }
                    }
                    cur_pt = pt;
                    b = next(system, nodes, val)?;
                }
            }
            let mut body = next(system, nodes, bindings)?;
            while body != NO_NODE {
                cur_pt = self.build_stmt(system, nodes, body, cur_pt, depth + 1)?;
                body = next(system, nodes, body)?;
            }
            return Ok(cur_pt);
        }
        if w == b"c/free" || w == b"free" || w == b"drop" {
            let pt = self.add_node(span(system, nodes, node)?);
            self.add_edge(prev, pt);
            let arg = child(system, nodes, node, 1)?;
            if let Some(s) = symbol(system, nodes, arg)? {
                let mut i = 0;
                while i < self.origin_count {
                    if self.origin_names[i] == s {
                        let loans = self.origin_loans[i];
                        let mut l = 0u8;
                        while (l as usize) < self.loan_count {
                            if loans & (1u64 << l) != 0 {
                                self.invalidate_loan_at(l, pt);
                            }
                            l += 1;
                        }
                    }
                    i += 1;
                }
            }
            return Ok(pt);
        }
        if w == b"if" {
            let cond = child(system, nodes, node, 1)?;
            let then_b = child(system, nodes, node, 2)?;
            let else_b = child(system, nodes, node, 3)?;
            let cond_pt = self.add_node(span(system, nodes, cond)?);
            self.add_edge(prev, cond_pt);
            self.note_uses(system, nodes, cond, cond_pt, 0)?;
            let t_end = self.build_stmt(system, nodes, then_b, cond_pt, depth + 1)?;
            let e_end = if else_b != NO_NODE {
                self.build_stmt(system, nodes, else_b, cond_pt, depth + 1)?
            } else {
                cond_pt
            };
            let join = self.add_node(span(system, nodes, node)?);
            self.add_edge(t_end, join);
            self.add_edge(e_end, join);
            return Ok(join);
        }
        if w == b"begin" {
            let mut cur_pt = prev;
            let mut c = child(system, nodes, node, 1)?;
            while c != NO_NODE {
                cur_pt = self.build_stmt(system, nodes, c, cur_pt, depth + 1)?;
                c = next(system, nodes, c)?;
            }
            return Ok(cur_pt);
        }
        let pt = self.add_node(span(system, nodes, node)?);
        self.add_edge(prev, pt);
        self.note_uses(system, nodes, node, pt, 0)?;
        Ok(pt)
    }
}

/// Helper to compute a deterministic non-zero field ID from a field symbol name.
pub fn field_id_of(name: &[u8]) -> u32 {
    let h = hash_bytes(name) as u32;
    if h == DEREF_FIELD_ID { 1 } else { h }
}
