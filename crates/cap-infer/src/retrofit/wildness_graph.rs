// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT


use super::MAX_VARS;
use super::PointerKind;
use super::SpatialClass;

/// Non-unification wildness localization graph (`RETRO-005`).
/// Tracks directional flow edges (`from -> to`) and `itype` quarantine boundaries
/// so a single wild pointer does not unify unrelated checked variables, and ranks
/// each wild root by how many downstream variables fixing it unlocks.
pub struct WildnessGraph {
    pub count: usize,
    pub wild: [bool; MAX_VARS],
    pub itype_boundary: [bool; MAX_VARS],
    pub class: [SpatialClass; MAX_VARS],
    pub(super) edges: [(usize, usize); MAX_VARS * 2],
    pub(super) edge_count: usize,
}

impl WildnessGraph {
    pub fn add_flow(&mut self, from: usize, to: usize) {
        if from < self.count && to < self.count && self.edge_count < self.edges.len() {
            self.edges[self.edge_count] = (from, to);
            self.edge_count += 1;
        }
    }

    pub fn mark_itype_boundary(&mut self, v: usize) {
        if v < self.count {
            self.itype_boundary[v] = true;
        }
    }

    pub fn mark_wild(&mut self, v: usize) {
        if v < self.count {
            self.wild[v] = true;
        }
    }

    pub fn new(count: usize) -> WildnessGraph {
        let n = if count > MAX_VARS { MAX_VARS } else { count };
        WildnessGraph {
            count: n,
            wild: [false; MAX_VARS],
            itype_boundary: [false; MAX_VARS],
            class: [SpatialClass::Unchecked; MAX_VARS],
            edges: [(0, 0); MAX_VARS * 2],
            edge_count: 0,
        }
    }

    /// Propagate wildness and cross-TU spatial classes forward without crossing
    /// `itype_boundary` nodes (non-unification containment).
    pub fn solve(&mut self) {
        let mut changed = true;
        while changed {
            changed = false;
            let mut e = 0;
            while e < self.edge_count {
                let (u, v) = self.edges[e];
                let joined = self.class[v].join(self.class[u]);
                if joined != self.class[v] {
                    self.class[v] = joined;
                    changed = true;
                }
                if self.wild[u] && !self.itype_boundary[v] && !self.wild[v] {
                    self.wild[v] = true;
                    changed = true;
                }
                e += 1;
            }
        }
    }

    /// Return the index of the highest-impact wild root to fix first.
    pub fn top_unlock_root(&self) -> Option<(usize, usize)> {
        let mut best_v = 0usize;
        let mut best_score = 0usize;
        let mut found = false;
        let mut v = 0;
        while v < self.count {
            if self.wild[v] {
                let score = self.unlocking_impact(v) + 1;
                if !found || score > best_score {
                    found = true;
                    best_v = v;
                    best_score = score;
                }
            }
            v += 1;
        }
        if found {
            Some((best_v, best_score))
        } else {
            None
        }
    }

    /// Compute unlocking impact of converting root `root` from wild to checked:
    /// counts how many reachable wild variables (not crossing `itype_boundary`)
    /// depend on `root`.
    pub fn unlocking_impact(&self, root: usize) -> usize {
        if root >= self.count || !self.wild[root] {
            return 0;
        }
        let mut seen = [false; MAX_VARS];
        let mut queue = [0usize; MAX_VARS];
        let mut head = 0usize;
        let mut tail = 0usize;
        seen[root] = true;
        queue[tail] = root;
        tail += 1;
        let mut unlocked = 0usize;
        while head < tail {
            let u = queue[head];
            head += 1;
            let mut e = 0;
            while e < self.edge_count {
                let (a, b) = self.edges[e];
                if a == u && !self.itype_boundary[b] && !seen[b] {
                    seen[b] = true;
                    unlocked += 1;
                    queue[tail] = b;
                    tail += 1;
                }
                e += 1;
            }
        }
        unlocked
    }
}

impl WildnessGraph {
    /// Classify pointer `v` into `SAFE` (single object), `SEQ` (buffer/slice arithmetic),
    /// or `WILD` (quarantined type-punned / int-to-ptr cast).
    pub fn pointer_kind(&self, v: usize) -> PointerKind {
        if v >= self.count {
            return PointerKind::Safe;
        }
        if self.wild[v] {
            PointerKind::Wild
        } else if self.class[v] == SpatialClass::Buffer {
            PointerKind::Seq
        } else {
            PointerKind::Safe
        }
    }
}
