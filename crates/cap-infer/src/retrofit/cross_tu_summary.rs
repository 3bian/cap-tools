// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT


use super::EscapeState;
use super::MAX_VARS;
use super::SpatialClass;
use super::SummaryNode;
use super::SummaryNodeKind;
use super::push_bytes;
use super::push_u32;

/// Cross-TU pointer-flow and allocation-escape summary over canonical CAP LISP (`RETRO-016`, `INF-008`).
/// Performs SSAF-style transitive edge reduction eliminating local bindings while preserving
/// global boundary facts and `(loc ...)` coordinates.
pub struct CrossTuSummary {
    pub nodes: [SummaryNode; MAX_VARS],
    pub count: usize,
    pub edges: [(usize, usize); MAX_VARS * 2],
    pub edge_count: usize,
}

impl CrossTuSummary {
    pub fn add_edge(&mut self, from: usize, to: usize) {
        if from >= self.count || to >= self.count || from == to {
            return;
        }
        let mut i = 0;
        while i < self.edge_count {
            if self.edges[i] == (from, to) {
                return;
            }
            i += 1;
        }
        if self.edge_count < self.edges.len() {
            self.edges[self.edge_count] = (from, to);
            self.edge_count += 1;
        }
    }

    pub fn add_node(&mut self, node: SummaryNode) -> Option<usize> {
        if self.count >= MAX_VARS {
            return None;
        }
        let id = self.count;
        self.nodes[id] = node;
        self.count += 1;
        Some(id)
    }

    /// Emit canonical `.facts` records preserving `(loc ...)` line provenance.
    pub fn emit_facts(&self, out: &mut [u8]) -> usize {
        let mut pos = 0usize;
        let mut i = 0;
        while i < self.count {
            let n = self.nodes[i];
            push_bytes(out, &mut pos, b"(retrofit-summary {:node ");
            push_u32(out, &mut pos, i as u32);
            push_bytes(out, &mut pos, b", :spatial ");
            push_bytes(
                out,
                &mut pos,
                match n.spatial {
                    SpatialClass::Unchecked => b":unchecked",
                    SpatialClass::Single => b":single",
                    SpatialClass::Buffer => b":buffer",
                },
            );
            push_bytes(out, &mut pos, b", :escape ");
            push_bytes(
                out,
                &mut pos,
                match n.escape {
                    EscapeState::NoEscape => b":none",
                    EscapeState::EscapesToCallee => b":callee",
                    EscapeState::EscapesToReturnOrHeap => b":return-or-heap",
                    EscapeState::SharedEscape => b":shared",
                },
            );
            push_bytes(out, &mut pos, b", :line ");
            push_u32(out, &mut pos, n.loc_line);
            push_bytes(out, &mut pos, b"})\n");
            i += 1;
        }
        pos
    }

    /// Link two reduced TU summaries across explicit `(from_a, to_b)` cross-TU call edges.
    pub fn link(
        a: &CrossTuSummary,
        b: &CrossTuSummary,
        cross_edges: &[(usize, usize)],
    ) -> CrossTuSummary {
        let mut merged = CrossTuSummary::new();
        let mut i = 0;
        while i < a.count {
            let _ = merged.add_node(a.nodes[i]);
            i += 1;
        }
        let offset = merged.count;
        i = 0;
        while i < b.count {
            let _ = merged.add_node(b.nodes[i]);
            i += 1;
        }
        let mut e = 0;
        while e < a.edge_count {
            merged.add_edge(a.edges[e].0, a.edges[e].1);
            e += 1;
        }
        e = 0;
        while e < b.edge_count {
            merged.add_edge(offset + b.edges[e].0, offset + b.edges[e].1);
            e += 1;
        }
        e = 0;
        while e < cross_edges.len() {
            let (u, v) = cross_edges[e];
            if u < a.count && v < b.count {
                merged.add_edge(u, offset + v);
            }
            e += 1;
        }
        merged.solve();
        merged
    }

    pub fn new() -> CrossTuSummary {
        CrossTuSummary {
            nodes: [SummaryNode::new(SummaryNodeKind::Local, 0); MAX_VARS],
            count: 0,
            edges: [(0, 0); MAX_VARS * 2],
            edge_count: 0,
        }
    }

    /// SSAF-style transitive edge reduction: eliminates all `SummaryNodeKind::Local` bindings
    /// and retains only boundary-to-boundary edges with solved spatial/escape/wildness summaries.
    pub fn reduce_transitive(&mut self) -> CrossTuSummary {
        self.solve();
        let mut out = CrossTuSummary::new();
        let mut map = [usize::MAX; MAX_VARS];
        let mut i = 0;
        while i < self.count {
            if self.nodes[i].kind.is_boundary()
                && let Some(new_id) = out.add_node(self.nodes[i])
            {
                map[i] = new_id;
            }
            i += 1;
        }
        // For each boundary node u, BFS through Local nodes to find directly reachable boundary nodes v.
        i = 0;
        while i < self.count {
            if map[i] != usize::MAX {
                let mut seen = [false; MAX_VARS];
                let mut queue = [0usize; MAX_VARS];
                let mut head = 0usize;
                let mut tail = 0usize;
                seen[i] = true;
                queue[tail] = i;
                tail += 1;
                while head < tail {
                    let u = queue[head];
                    head += 1;
                    let mut e = 0;
                    while e < self.edge_count {
                        let (a, b) = self.edges[e];
                        if a == u && !seen[b] {
                            seen[b] = true;
                            if map[b] != usize::MAX {
                                out.add_edge(map[i], map[b]);
                            } else {
                                queue[tail] = b;
                                tail += 1;
                            }
                        }
                        e += 1;
                    }
                }
            }
            i += 1;
        }
        out.solve();
        out
    }

    /// Propagate spatial classes, escape states, and non-unification wildness inside the TU.
    pub fn solve(&mut self) {
        let mut changed = true;
        while changed {
            changed = false;
            let mut e = 0;
            while e < self.edge_count {
                let (u, v) = self.edges[e];
                let sp = self.nodes[v].spatial.join(self.nodes[u].spatial);
                if sp != self.nodes[v].spatial {
                    self.nodes[v].spatial = sp;
                    changed = true;
                }
                let esc = self.nodes[v].escape.join(self.nodes[u].escape);
                if esc != self.nodes[v].escape {
                    self.nodes[v].escape = esc;
                    changed = true;
                }
                if self.nodes[u].wild && !self.nodes[v].itype_boundary && !self.nodes[v].wild {
                    self.nodes[v].wild = true;
                    changed = true;
                }
                e += 1;
            }
        }
    }
}
