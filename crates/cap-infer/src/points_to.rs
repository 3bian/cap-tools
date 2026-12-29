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

pub mod points_to_status;
pub mod polonius_cfg;
pub mod polonius_status;
pub mod steensgaard;
pub mod temporal_conflict;
pub mod temporal_fallback;

use cap_common::system::system::System;
use cap_common::text::field::Field;
use cap_common::window::arena::Arena;
use cap_common::window::hash_index::HashIndex;
use cap_common::window::hash_index::hash_bytes;
use cap_common::window::worklist::Worklist;

use crate::error::Error;
use crate::error::window;
pub use crate::points_to::points_to_status::PointsToStatus;
pub use crate::points_to::polonius_cfg::PoloniusCfg;
pub use crate::points_to::polonius_status::PoloniusStatus;
pub use crate::points_to::steensgaard::Steensgaard;
pub use crate::points_to::temporal_conflict::TemporalConflict;
pub use crate::points_to::temporal_fallback::TemporalFallback;

pub const DEFAULT_ANDERSEN_STEPS: u32 = 50_000;

pub const DEFAULT_POLONIUS_STEPS: u32 = 16_384;

pub const DEREF_FIELD_ID: u32 = 0;

pub const MAX_CFG_EDGES: usize = 256;

pub const MAX_CFG_NODES: usize = 128;

pub const MAX_CONFLICTS: usize = 32;

pub const MAX_POL_LOANS: usize = 64;

pub const MAX_PTS_SITES: u32 = (PTS_WORDS * 64) as u32;

/// Number of 64-bit bitset words per points-to set (8 * 64 = 512 distinct allocation sites).
pub const PTS_WORDS: usize = 8;

const EDGE_COPY: u8 = 1;
const EDGE_LOAD: u8 = 2;
const EDGE_REC_SIZE: usize = 16;
const EDGE_STORE: u8 = 3;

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

    /// `(*base).field = src` (use `DEREF_FIELD_ID` for `*pp = src`).
    pub fn add_store(&mut self, base: u32, field: u32, src: u32) -> Result<(), Error> {
        self.steensgaard.union(base, src);
        self.push_edge(EDGE_STORE, base, src, field)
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

    pub fn new_site(&mut self) -> u32 {
        let id = self.site_count;
        if self.site_count < MAX_PTS_SITES {
            self.site_count += 1;
        }
        id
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

    pub fn points_to_site(&self, var: u32, site: u32) -> bool {
        if site >= MAX_PTS_SITES {
            return false;
        }
        let bits = self.get_pts(var);
        bits[(site / 64) as usize] & (1u64 << (site % 64)) != 0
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

    pub fn site_count(&self) -> u32 {
        self.site_count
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

    pub fn var_count(&self) -> u32 {
        self.var_count
    }
}

/// Helper to compute a deterministic non-zero field ID from a field symbol name.
pub fn field_id_of(name: &[u8]) -> u32 {
    let h = hash_bytes(name) as u32;
    if h == DEREF_FIELD_ID { 1 } else { h }
}
