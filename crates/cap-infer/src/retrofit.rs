// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! LISP-direct safety retrofitting passes (`RETRO-004`, `RETRO-005`, `RETRO-007`,
//! `INF-007`, `RUSTC-005`):
//! - Cross-TU spatial lattice (`Unchecked < Single < Buffer`) and non-unification
//!   wildness localization with unlocking-impact ranking.
//! - Polonius-inspired `Loan`/`OriginSet` permissive (`Must`) vs strict (`May`)
//!   lifetime analysis (including container invalidation & destructor-use checks).
//! - Versioned `-fspatial-safety=N` / `-Wunsafe-buffer-usage` diagnostic profile
//!   filtering with `argv`-in-`main` and non-dereferenced one-past-the-end exclusions.
//! - Lifetime-checked Rust FFI signature emission from lowered C/C++ safety metadata.

use cap_common::lisp::kind::Kind as NodeKind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::error::Error;
use crate::source::{child, get, head, headed, is_map, is_vector, next};

pub const MAX_VARS: usize = 64;
pub const MAX_LOANS: usize = 64;

/// Cross-TU spatial pointer classification lattice: `Unchecked < Single < Buffer`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SpatialClass {
    Unchecked = 0,
    Single = 1,
    Buffer = 2,
}

impl SpatialClass {
    pub fn join(self, other: SpatialClass) -> SpatialClass {
        if (self as u8) >= (other as u8) {
            self
        } else {
            other
        }
    }
}

/// Non-unification wildness localization graph (`RETRO-005`).
/// Tracks directional flow edges (`from -> to`) and `itype` quarantine boundaries
/// so a single wild pointer does not unify unrelated checked variables, and ranks
/// each wild root by how many downstream variables fixing it unlocks.
pub struct WildnessGraph {
    pub count: usize,
    pub wild: [bool; MAX_VARS],
    pub itype_boundary: [bool; MAX_VARS],
    pub class: [SpatialClass; MAX_VARS],
    edges: [(usize, usize); MAX_VARS * 2],
    edge_count: usize,
}

impl WildnessGraph {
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

    pub fn add_flow(&mut self, from: usize, to: usize) {
        if from < self.count && to < self.count && self.edge_count < self.edges.len() {
            self.edges[self.edge_count] = (from, to);
            self.edge_count += 1;
        }
    }

    pub fn mark_wild(&mut self, v: usize) {
        if v < self.count {
            self.wild[v] = true;
        }
    }

    pub fn mark_itype_boundary(&mut self, v: usize) {
        if v < self.count {
            self.itype_boundary[v] = true;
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
}

/// Polonius-inspired lifetime analysis mode (`INF-007`, `RETRO-007`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LifetimeMode {
    /// Permissive (`Must`): only flags definite UAF/dangling uses; opaque external loans allowed.
    Permissive,
    /// Strict (`May`): flags possible dangling/invalidated uses, use-after-move,
    /// container invalidation, and destructor-use hazards.
    Strict,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LoanIssue {
    DanglingUse,
    UseAfterMove,
    ContainerInvalidated,
    UseAfterDestructor,
}

#[derive(Clone, Copy)]
pub struct Loan {
    pub owner: u8,
    pub active: bool,
    pub maybe_invalidated: bool,
    pub definitely_dead: bool,
    pub moved: bool,
    pub container_mutated: bool,
    pub destroyed: bool,
    pub opaque_external: bool,
}

impl Loan {
    pub fn new(owner: u8) -> Loan {
        Loan {
            owner,
            active: true,
            maybe_invalidated: false,
            definitely_dead: false,
            moved: false,
            container_mutated: false,
            destroyed: false,
            opaque_external: false,
        }
    }
}

/// OriginSet tracks active loans for a pointer/reference variable (capped at `MAX_LOANS`).
/// Note: nested double-indirection (`int**`) and per-array-element tracking are approximated
/// conservatively at the aggregate container origin (documented per `INF-007`/`RETRO-007`).
pub struct OriginSet {
    pub loans: [Loan; MAX_LOANS],
    pub count: usize,
}

impl OriginSet {
    pub fn new() -> OriginSet {
        OriginSet {
            loans: [Loan::new(0); MAX_LOANS],
            count: 0,
        }
    }

    pub fn add(&mut self, loan: Loan) -> Option<usize> {
        if self.count >= MAX_LOANS {
            return None;
        }
        let idx = self.count;
        self.loans[idx] = loan;
        self.count += 1;
        Some(idx)
    }

    pub fn mark_moved(&mut self, owner: u8) {
        let mut i = 0;
        while i < self.count {
            if self.loans[i].owner == owner {
                self.loans[i].moved = true;
                self.loans[i].maybe_invalidated = true;
            }
            i += 1;
        }
    }

    pub fn mark_container_mutated(&mut self, owner: u8) {
        let mut i = 0;
        while i < self.count {
            if self.loans[i].owner == owner {
                self.loans[i].container_mutated = true;
                self.loans[i].maybe_invalidated = true;
            }
            i += 1;
        }
    }

    pub fn mark_destroyed(&mut self, owner: u8, definite: bool) {
        let mut i = 0;
        while i < self.count {
            if self.loans[i].owner == owner {
                self.loans[i].destroyed = true;
                self.loans[i].maybe_invalidated = true;
                if definite {
                    self.loans[i].definitely_dead = true;
                }
            }
            i += 1;
        }
    }

    pub fn check_use(&self, mode: LifetimeMode) -> Result<(), LoanIssue> {
        let mut i = 0;
        while i < self.count {
            let l = self.loans[i];
            if l.active {
                if l.definitely_dead {
                    return Err(if l.destroyed {
                        LoanIssue::UseAfterDestructor
                    } else {
                        LoanIssue::DanglingUse
                    });
                }
                if mode == LifetimeMode::Strict && !l.opaque_external {
                    if l.moved {
                        return Err(LoanIssue::UseAfterMove);
                    }
                    if l.container_mutated {
                        return Err(LoanIssue::ContainerInvalidated);
                    }
                    if l.destroyed {
                        return Err(LoanIssue::UseAfterDestructor);
                    }
                    if l.maybe_invalidated {
                        return Err(LoanIssue::DanglingUse);
                    }
                }
            }
            i += 1;
        }
        Ok(())
    }
}

/// Versioned `-fspatial-safety=N` / `-Wunsafe-buffer-usage` diagnostic profile (`RETRO-005`).
pub struct SpatialProfile {
    pub level: u8,
    pub warn_unsafe_buffer_usage: bool,
}

impl SpatialProfile {
    pub fn new(level: u8, warn_unsafe_buffer_usage: bool) -> SpatialProfile {
        SpatialProfile {
            level,
            warn_unsafe_buffer_usage,
        }
    }

    /// Returns `true` if the site should be diagnosed, explicitly excluding:
    /// - `argv` indexing inside `main`
    /// - non-dereferenced one-past-the-end pointer formation (e.g. `std::accumulate(a, a + N, 0)`)
    pub fn should_warn(
        &self,
        in_main: bool,
        var_name: &[u8],
        is_dereferenced: bool,
        is_one_past_end: bool,
    ) -> bool {
        if self.level == 0 && !self.warn_unsafe_buffer_usage {
            return false;
        }
        if in_main && var_name == b"argv" {
            return false;
        }
        if is_one_past_end && !is_dereferenced {
            return false;
        }
        true
    }
}

/// Lowered C/C++ header metadata consumed to emit lifetime-checked Rust FFI signatures (`RETRO-007`, `RUSTC-005`).
pub struct FfiParamMeta<'a> {
    pub name: &'a [u8],
    pub elem_ty: &'a [u8],
    pub is_mut: bool,
    pub lifetimebound: bool,
    pub noescape: bool,
    pub has_count: bool,
}

fn push_bytes(out: &mut [u8], pos: &mut usize, bytes: &[u8]) {
    let mut i = 0;
    while i < bytes.len() && *pos < out.len() {
        out[*pos] = bytes[i];
        *pos += 1;
        i += 1;
    }
}

/// Write a lifetime-checked Rust FFI signature (e.g. `pub fn view<'a>(p: &'a [u8]) -> &'a u8`)
/// into `out`, returning the number of bytes written.
pub fn emit_rust_ffi_signature(
    fn_name: &[u8],
    params: &[FfiParamMeta<'_>],
    ret_elem_ty: Option<&[u8]>,
    ret_is_mut: bool,
    out: &mut [u8],
) -> usize {
    let mut pos = 0usize;
    let mut needs_lt = false;
    let mut i = 0;
    while i < params.len() {
        if params[i].lifetimebound {
            needs_lt = true;
            break;
        }
        i += 1;
    }
    push_bytes(out, &mut pos, b"pub fn ");
    push_bytes(out, &mut pos, fn_name);
    if needs_lt {
        push_bytes(out, &mut pos, b"<'a>");
    }
    push_bytes(out, &mut pos, b"(");
    i = 0;
    while i < params.len() {
        if i > 0 {
            push_bytes(out, &mut pos, b", ");
        }
        let p = &params[i];
        push_bytes(out, &mut pos, p.name);
        push_bytes(out, &mut pos, b": ");
        if p.lifetimebound {
            push_bytes(out, &mut pos, if p.is_mut { b"&'a mut " } else { b"&'a " });
        } else if p.noescape || p.has_count {
            push_bytes(out, &mut pos, if p.is_mut { b"&mut " } else { b"&" });
        } else {
            push_bytes(out, &mut pos, if p.is_mut { b"*mut " } else { b"*const " });
        }
        if p.has_count {
            push_bytes(out, &mut pos, b"[");
            push_bytes(out, &mut pos, p.elem_ty);
            push_bytes(out, &mut pos, b"]");
        } else {
            push_bytes(out, &mut pos, p.elem_ty);
        }
        i += 1;
    }
    push_bytes(out, &mut pos, b")");
    if let Some(rt) = ret_elem_ty {
        push_bytes(out, &mut pos, b" -> ");
        if needs_lt {
            push_bytes(
                out,
                &mut pos,
                if ret_is_mut { b"&'a mut " } else { b"&'a " },
            );
        }
        push_bytes(out, &mut pos, rt);
    }
    pos
}

/// Quarantine directive classification for ABI opt-out & file-wide pragma decomposition (`RETRO-004` / task `1.5`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum QuarantineKind {
    None,
    AbiAssumeUnsafeIndexable,
    FileWideAllowUnsafeBuffers,
    SiteLevelUnsafeTodo,
}

/// Inspect a C/C++ line for quarantine markers so file-wide `#pragma allow_unsafe_buffers`
/// can be decomposed into site-level `(unsafe {:safety "..."} ...)` markers while
/// hot/SIMD files can opt out via `__ptrcheck_abi_assume_unsafe_indexable()`.
pub fn classify_quarantine(line: &[u8]) -> QuarantineKind {
    if contains_subslice(line, b"__ptrcheck_abi_assume_unsafe_indexable") {
        QuarantineKind::AbiAssumeUnsafeIndexable
    } else if contains_subslice(line, b"allow_unsafe_buffers") {
        QuarantineKind::FileWideAllowUnsafeBuffers
    } else if contains_subslice(line, b"UNSAFE_TODO") || contains_subslice(line, b"unsafe {:safety")
    {
        QuarantineKind::SiteLevelUnsafeTodo
    } else {
        QuarantineKind::None
    }
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > haystack.len() {
        return false;
    }
    let mut i = 0;
    while i + needle.len() <= haystack.len() {
        if &haystack[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

// ============================================================================
// LISP-Direct Retrofitting Expansion (`RETRO-015`..`RETRO-018`, `INF-008`, `INF-TST-004`)
// ============================================================================

/// Assurance guarantee model (`RETRO-015` / `DEC-015`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AssuranceMode {
    /// Sound verification (zero false negatives: `cap-prove`/`cap-kernel`, Frama-C/Eva, Goblint, CSolve).
    Sound,
    /// Low-noise bug-finding (`-Wlifetime-safety-permissive`, Infer:Pulse).
    BugFinding,
}

/// Selected retrofitting pipeline strategy derived from the 4 orthogonal constraints (`RETRO-015`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RetrofitStrategy {
    /// Preserve external `__single` ABI with dependent bounds attributes (`:counted-by`, `:sized-by`).
    DependentBoundsAbiStable,
    /// Rewrite signatures and locals to checked views (`(slice T)` / `std::span` / `(own T)`).
    CheckedViewsRewrite,
    /// Zero-trap / zero-ABI-change sound verification (abstract interpretation / `cap-prove upgrade --erase-traps`).
    ZeroTrapSoundVerification,
    /// Zero-ABI bug-finding pass (`-Wlifetime-safety-permissive`, Infer:Pulse) - never claimed sound.
    BugFindingOnly,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RetrofitProfileError {
    /// ISO C++ Safety Profiles missed C++26 (WG21 discontinued Safe C++, Oct 2026 ballot stalled).
    AssumesUnimplementedIsoCppProfiles,
    /// Bug-finding passes MUST NOT be reported as sound zero-false-negative verification.
    ConflatedSoundnessWithBugFinding,
    /// External ABI stability forbids rewriting public signatures to wide spans/fat pointers.
    AbiRewriteConflict,
}

/// Four-constraint retrofit pipeline selector (`RETRO-015` / `DEC-015`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RetrofitProfile {
    pub abi_stable: bool,
    pub allow_runtime_traps: bool,
    pub allow_signature_rewrites: bool,
    pub assurance_mode: AssuranceMode,
    pub assumes_iso_cpp_safety_profiles: bool,
    pub claims_soundness_from_bug_finder: bool,
}

impl RetrofitProfile {
    pub fn validate(&self) -> Result<RetrofitStrategy, RetrofitProfileError> {
        if self.assumes_iso_cpp_safety_profiles {
            return Err(RetrofitProfileError::AssumesUnimplementedIsoCppProfiles);
        }
        if self.claims_soundness_from_bug_finder && self.assurance_mode == AssuranceMode::BugFinding
        {
            return Err(RetrofitProfileError::ConflatedSoundnessWithBugFinding);
        }
        if self.abi_stable && self.allow_signature_rewrites {
            return Err(RetrofitProfileError::AbiRewriteConflict);
        }
        if !self.allow_runtime_traps {
            return Ok(match self.assurance_mode {
                AssuranceMode::Sound => RetrofitStrategy::ZeroTrapSoundVerification,
                AssuranceMode::BugFinding => RetrofitStrategy::BugFindingOnly,
            });
        }
        if self.allow_signature_rewrites {
            Ok(RetrofitStrategy::CheckedViewsRewrite)
        } else {
            Ok(RetrofitStrategy::DependentBoundsAbiStable)
        }
    }
}

/// Allocation escape lattice for cross-TU summary reduction & `ptr-tidy` parity (`RETRO-016`, `INF-008`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EscapeState {
    NoEscape = 0,
    EscapesToCallee = 1,
    EscapesToReturnOrHeap = 2,
    SharedEscape = 3,
}

impl EscapeState {
    pub fn join(self, other: EscapeState) -> EscapeState {
        if (self as u8) >= (other as u8) {
            self
        } else {
            other
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SummaryNodeKind {
    Local,
    Param,
    Return,
    Global,
    CallbackArg,
}

impl SummaryNodeKind {
    pub fn is_boundary(self) -> bool {
        self != SummaryNodeKind::Local
    }
}

#[derive(Clone, Copy)]
pub struct SummaryNode {
    pub kind: SummaryNodeKind,
    pub spatial: SpatialClass,
    pub escape: EscapeState,
    pub wild: bool,
    pub itype_boundary: bool,
    pub loc_line: u32,
}

impl SummaryNode {
    pub const fn new(kind: SummaryNodeKind, loc_line: u32) -> SummaryNode {
        SummaryNode {
            kind,
            spatial: SpatialClass::Unchecked,
            escape: EscapeState::NoEscape,
            wild: false,
            itype_boundary: false,
            loc_line,
        }
    }
}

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
    pub fn new() -> CrossTuSummary {
        CrossTuSummary {
            nodes: [SummaryNode::new(SummaryNodeKind::Local, 0); MAX_VARS],
            count: 0,
            edges: [(0, 0); MAX_VARS * 2],
            edge_count: 0,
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
}

fn push_u32(out: &mut [u8], pos: &mut usize, mut v: u32) {
    if v == 0 {
        push_bytes(out, pos, b"0");
        return;
    }
    let mut digits = [0u8; 10];
    let mut len = 0usize;
    while v > 0 {
        digits[len] = b'0' + (v % 10) as u8;
        v /= 10;
        len += 1;
    }
    while len > 0 {
        len -= 1;
        push_bytes(out, pos, &digits[len..len + 1]);
    }
}

/// Target ownership representation for hybrid CAP LISP escape classification (`ptr-tidy` parity, `RETRO-016`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OwnershipTarget {
    OwnUnique,
    BorrowedLease,
    SharedRc,
    RawQuarantined,
}

#[derive(Clone, Copy)]
pub struct AllocationSite {
    pub escapes_function: bool,
    pub shared_across_owners: bool,
    pub cyclic_back_edge: bool,
    pub is_gsl_owner_template_alias: bool,
    pub is_unverifiable_void_ptr: bool,
    pub loc_line: u32,
}

/// Classify a heap allocation into `(own T)` / `unique_ptr`, borrowed/weak lease,
/// `shared_ptr`, or quarantined `unsafe`, enforcing the ~80% single-owner discipline
/// and preserving template-aliased `gsl::owner<T>` metadata (`RETRO-016`, `INF-008`).
pub fn classify_escape_ownership(site: &AllocationSite) -> OwnershipTarget {
    if site.is_unverifiable_void_ptr {
        return OwnershipTarget::RawQuarantined;
    }
    if site.is_gsl_owner_template_alias {
        return if site.shared_across_owners {
            if site.cyclic_back_edge {
                OwnershipTarget::BorrowedLease
            } else {
                OwnershipTarget::SharedRc
            }
        } else {
            OwnershipTarget::OwnUnique
        };
    }
    if site.shared_across_owners {
        if site.cyclic_back_edge {
            OwnershipTarget::BorrowedLease
        } else {
            OwnershipTarget::SharedRc
        }
    } else {
        OwnershipTarget::OwnUnique
    }
}

/// Semantic edge-case decisions for `libwebp`/`spanify` LISP rewriting (`RETRO-016`, `INF-008`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EdgeCaseDecision {
    /// Keep `__single` external callback/comparator ABI (e.g. `qsort`) behind a boundary shim.
    PreserveSingleCallbackAbi,
    /// Reject cross-allocation incremental pointer forging (`libwebp` `DoRemap`); require explicit size field.
    RefactorToExplicitSizeField,
    /// Require checked non-negative conversion before indexing a slice with signed `int` (`url_canon_ip`).
    CastSignedIndexChecked,
    /// Lower valid non-dereferenced `&arr[len]` frontier to empty-tail `(subslice arr len len)`.
    LowerToEmptyTailSubspan,
    /// Index is provably in-bounds (`0 <= idx < len`).
    InBoundsElement,
    /// Index is provably out-of-bounds (`idx < 0` or `idx > len`, or dereferencing `idx == len`).
    RejectOutOfBounds,
}

pub fn evaluate_callback_abi_edge(
    is_external_callback: bool,
    expects_single_abi: bool,
    arg_is_unsafe_indexable: bool,
) -> Option<EdgeCaseDecision> {
    if is_external_callback && expects_single_abi && arg_is_unsafe_indexable {
        Some(EdgeCaseDecision::PreserveSingleCallbackAbi)
    } else {
        None
    }
}

pub fn evaluate_pointer_forging_edge(cross_allocation_delta: bool) -> Option<EdgeCaseDecision> {
    if cross_allocation_delta {
        Some(EdgeCaseDecision::RefactorToExplicitSizeField)
    } else {
        None
    }
}

pub fn evaluate_array_index_edge(
    index_is_signed: bool,
    const_index: Option<i64>,
    array_len: u64,
    is_address_only: bool,
) -> EdgeCaseDecision {
    if let Some(k) = const_index {
        if k < 0 {
            return EdgeCaseDecision::RejectOutOfBounds;
        }
        let uk = k as u64;
        if uk == array_len {
            return if is_address_only {
                EdgeCaseDecision::LowerToEmptyTailSubspan
            } else {
                EdgeCaseDecision::RejectOutOfBounds
            };
        }
        if uk > array_len {
            return EdgeCaseDecision::RejectOutOfBounds;
        }
        return if index_is_signed {
            EdgeCaseDecision::CastSignedIndexChecked
        } else {
            EdgeCaseDecision::InBoundsElement
        };
    }
    if index_is_signed {
        EdgeCaseDecision::CastSignedIndexChecked
    } else {
        EdgeCaseDecision::InBoundsElement
    }
}

/// Structural re-entrancy stack-pinning violations directly over CAP LISP (`RETRO-017`, `RETRO-008`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PinningViolation {
    UncountedMember,
    UncountedCallArg,
    UncountedLocalVar,
    UncountedLambdaCapture,
    UnprotectedBorrowedView,
}

#[derive(Clone, Copy)]
pub struct ReentrancySite {
    pub has_uncounted_record_member: bool,
    pub passes_unpinned_raw_arg_across_reentrant_call: bool,
    pub holds_unpinned_local_across_reentrant_call: bool,
    pub closure_captures_uncounted_ptr: bool,
    pub uses_borrowed_slice_view: bool,
    pub protected_by_cap_lease: bool,
    pub protected_by_cheri_hardware: bool,
    pub locally_pinned_with_protect: bool,
}

/// Audit a CAP LISP record/call/local/closure site for WebKit Safer C++ structural re-entrancy
/// pinning rules and borrowed-view lease/CHERI pairing (`RETRO-017`, `RETRO-008`).
pub fn check_reentrancy_pinning(site: &ReentrancySite) -> Result<(), PinningViolation> {
    if site.has_uncounted_record_member {
        return Err(PinningViolation::UncountedMember);
    }
    if site.closure_captures_uncounted_ptr {
        return Err(PinningViolation::UncountedLambdaCapture);
    }
    if !site.locally_pinned_with_protect {
        if site.passes_unpinned_raw_arg_across_reentrant_call {
            return Err(PinningViolation::UncountedCallArg);
        }
        if site.holds_unpinned_local_across_reentrant_call {
            return Err(PinningViolation::UncountedLocalVar);
        }
    }
    if site.uses_borrowed_slice_view
        && !site.protected_by_cap_lease
        && !site.protected_by_cheri_hardware
    {
        return Err(PinningViolation::UnprotectedBorrowedView);
    }
    Ok(())
}

/// Oracle soundness classification for deallocation repair & neuro-symbolic lifting (`RETRO-018`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RepairOracleKind {
    SoundAbstractInterp,
    UnderApproxIsl,
    DynamicTestsOnly,
}

#[derive(Clone, Copy)]
pub struct RepairCandidate {
    pub oracle: RepairOracleKind,
    pub cap_lisp_check_ok: bool,
    pub cap_infer_clean: bool,
    pub cap_kernel_verified: bool,
    pub kernel_axioms: u32,
    pub introduces_double_free: bool,
    pub introduces_uaf: bool,
    pub unwinds_panic_across_ffi: bool,
    pub claims_sound_absence_of_bugs: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RepairRejectReason {
    DynamicTestsOnlyForbidden,
    UnderApproxClaimedSound,
    FailedLispCheck,
    FailedInferCheck,
    MissingKernelProof,
    NonZeroAxioms,
    IntroducesDoubleFree,
    IntroducesUaf,
    CrossFfiPanicUnwind,
}

/// Compiler & `cap-kernel` (`:axioms 0`) acceptance gate for static-analysis-guided
/// deallocation repair (`MemFix`/`SAVER`/`EffFix`) and neuro-symbolic lifting (`RETRO-018`).
pub fn verify_repair_or_lift_gate(cand: &RepairCandidate) -> Result<(), RepairRejectReason> {
    if cand.oracle == RepairOracleKind::DynamicTestsOnly {
        return Err(RepairRejectReason::DynamicTestsOnlyForbidden);
    }
    if cand.oracle == RepairOracleKind::UnderApproxIsl && cand.claims_sound_absence_of_bugs {
        return Err(RepairRejectReason::UnderApproxClaimedSound);
    }
    if !cand.cap_lisp_check_ok {
        return Err(RepairRejectReason::FailedLispCheck);
    }
    if !cand.cap_infer_clean {
        return Err(RepairRejectReason::FailedInferCheck);
    }
    if !cand.cap_kernel_verified {
        return Err(RepairRejectReason::MissingKernelProof);
    }
    if cand.kernel_axioms != 0 {
        return Err(RepairRejectReason::NonZeroAxioms);
    }
    if cand.introduces_double_free {
        return Err(RepairRejectReason::IntroducesDoubleFree);
    }
    if cand.introduces_uaf {
        return Err(RepairRejectReason::IntroducesUaf);
    }
    if cand.unwinds_panic_across_ffi {
        return Err(RepairRejectReason::CrossFfiPanicUnwind);
    }
    Ok(())
}

/// Inspect a canonical CAP LISP `(record Name [field1 ty1 ...])` node directly (`RETRO-017`),
/// returning `Err(PinningViolation::UncountedMember)` if any field has a raw `(ptr ...)` type
/// without `{:counted true}` / `(own ...)` ownership wrapping.
pub fn scan_lisp_record_reentrancy(
    system: &mut System,
    nodes: &mut Nodes,
    root: u32,
) -> Result<(), Error> {
    if !headed(system, nodes, root, b"record")? {
        return Ok(());
    }
    let name_node = child(system, nodes, root, 1)?;
    if name_node == NO_NODE {
        return Ok(());
    }
    let mut fields = next(system, nodes, name_node)?;
    if is_map(system, nodes, fields)? {
        fields = next(system, nodes, fields)?;
    }
    if !is_vector(system, nodes, fields)? {
        return Ok(());
    }
    let mut at = get(system, nodes, fields)?.first;
    while at != NO_NODE {
        let ty = next(system, nodes, at)?;
        if ty == NO_NODE {
            break;
        }
        let mut after_ty = next(system, nodes, ty)?;
        let mut counted = false;
        if is_map(system, nodes, after_ty)? {
            let c = crate::source::lookup(system, nodes, after_ty, b":counted")?;
            if c != NO_NODE
                && let Some(sym) = crate::source::symbol(system, nodes, c)?
                && sym.is(b"true")
            {
                counted = true;
            }
            after_ty = next(system, nodes, after_ty)?;
        }
        if !counted && headed(system, nodes, ty, b"ptr")? {
            return Err(Error::Lisp(cap_common::lisp::error::Error::Window(
                cap_common::window::error::Error::System(1),
            )));
        }
        let _ = get(system, nodes, at)?.kind == NodeKind::Symbol;
        at = after_ty;
    }
    Ok(())
}

/// Returns `true` if a canonical CAP LISP `(record ...)` form contains an uncounted raw `(ptr ...)` field.
pub fn lisp_record_has_uncounted_member(
    system: &mut System,
    nodes: &mut Nodes,
    root: u32,
) -> Result<bool, Error> {
    if !headed(system, nodes, root, b"record")? {
        return Ok(false);
    }
    let name_node = child(system, nodes, root, 1)?;
    if name_node == NO_NODE {
        return Ok(false);
    }
    let mut fields = next(system, nodes, name_node)?;
    if is_map(system, nodes, fields)? {
        fields = next(system, nodes, fields)?;
    }
    if !is_vector(system, nodes, fields)? {
        return Ok(false);
    }
    let mut at = get(system, nodes, fields)?.first;
    while at != NO_NODE {
        let ty = next(system, nodes, at)?;
        if ty == NO_NODE {
            break;
        }
        let mut after_ty = next(system, nodes, ty)?;
        let mut counted = false;
        if is_map(system, nodes, after_ty)? {
            let c = crate::source::lookup(system, nodes, after_ty, b":counted")?;
            if c != NO_NODE
                && let Some(sym) = crate::source::symbol(system, nodes, c)?
                && sym.is(b"true")
            {
                counted = true;
            }
            after_ty = next(system, nodes, after_ty)?;
        }
        if !counted && headed(system, nodes, ty, b"ptr")? {
            return Ok(true);
        }
        let _ = head(system, nodes, ty)?;
        at = after_ty;
    }
    Ok(false)
}

/// Live `WildnessGraph` pointer classification (`RETRO-023`, `INF-013`, `INF-TST-007`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PointerKind {
    Safe,
    Seq,
    Wild,
}

impl PointerKind {
    pub fn name(self) -> &'static [u8] {
        match self {
            PointerKind::Safe => b"safe",
            PointerKind::Seq => b"seq",
            PointerKind::Wild => b"wild",
        }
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

/// Live LISP-direct `WildnessGraph` analysis over a canonical CAP LISP `(defn ...)`.
pub struct WildnessPass {
    pub function: crate::text::Name,
    pub names: [crate::text::Name; MAX_VARS],
    pub spans: [cap_common::lisp::span::Span; MAX_VARS],
    pub graph: WildnessGraph,
    pub count: usize,
}

impl WildnessPass {
    pub fn empty() -> WildnessPass {
        let zspan = cap_common::lisp::span::Span::new(
            0,
            cap_common::lisp::position::Position::new(),
            0,
        );
        WildnessPass {
            function: crate::text::Name::new(),
            names: [crate::text::Name::new(); MAX_VARS],
            spans: [zspan; MAX_VARS],
            graph: WildnessGraph::new(0),
            count: 0,
        }
    }

    fn intern(
        &mut self,
        name: crate::text::Name,
        sp: cap_common::lisp::span::Span,
    ) -> Option<usize> {
        let mut i = 0;
        while i < self.count {
            if self.names[i] == name {
                return Some(i);
            }
            i += 1;
        }
        if self.count >= MAX_VARS {
            return None;
        }
        let id = self.count;
        self.names[id] = name;
        self.spans[id] = sp;
        self.count += 1;
        self.graph.count = self.count;
        Some(id)
    }

    fn find(&self, name: &crate::text::Name) -> Option<usize> {
        let mut i = 0;
        while i < self.count {
            if self.names[i] == *name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn kind_of(&self, name: &[u8]) -> Option<PointerKind> {
        let mut i = 0;
        while i < self.count {
            if self.names[i].is(name) {
                return Some(self.graph.pointer_kind(i));
            }
            i += 1;
        }
        None
    }

    pub fn top_unlock_root_named(&self) -> Option<(crate::text::Name, usize, cap_common::lisp::span::Span)> {
        let (idx, score) = self.graph.top_unlock_root()?;
        if idx < self.count {
            Some((self.names[idx], score, self.spans[idx]))
        } else {
            None
        }
    }

    fn is_ptr_type(system: &mut System, nodes: &mut Nodes, ty: u32) -> Result<bool, Error> {
        Ok(match head(system, nodes, ty)? {
            Some(h) => {
                h.is(b"ptr")
                    || h.is(b"cap")
                    || h.is(b"slice")
                    || h.is(b"slice-mut")
                    || h.is(b"own")
            }
            None => false,
        })
    }

    fn is_wild_cast(system: &mut System, nodes: &mut Nodes, expr: u32) -> Result<bool, Error> {
        let h = match head(system, nodes, expr)? {
            Some(h) => h,
            None => return Ok(false),
        };
        let w = h.get();
        if w == b"inttoptr" || w == b"bitcast" {
            return Ok(true);
        }
        if w == b"cast" || w == b"the" {
            let ty = child(system, nodes, expr, 1)?;
            let inner = child(system, nodes, expr, 2)?;
            if Self::is_ptr_type(system, nodes, ty)? {
                if crate::source::integer(system, nodes, inner)?.is_some() {
                    return Ok(true);
                }
                if let Some(ih) = head(system, nodes, inner)?
                    && (ih.is(b"add.wrap")
                        || ih.is(b"add.trap")
                        || ih.is(b"or")
                        || ih.is(b"and")
                        || ih.is(b"ptrtoint"))
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Build and solve a live `WildnessGraph` for a canonical CAP LISP `(defn ...)` form.
    pub fn analyse_function(system: &mut System, nodes: &mut Nodes) -> Result<WildnessPass, Error> {
        let mut pass = WildnessPass::empty();
        if !headed(system, nodes, 0, b"defn")? {
            return Ok(pass);
        }
        let name_node = child(system, nodes, 0, 1)?;
        if let Some(n) = crate::source::symbol(system, nodes, name_node)? {
            pass.function = n;
        }
        let mut at = next(system, nodes, name_node)?;
        if is_map(system, nodes, at)? {
            at = next(system, nodes, at)?;
        }
        let params = at;
        if is_vector(system, nodes, params)? {
            let mut p = get(system, nodes, params)?.first;
            while p != NO_NODE {
                let (pn, _) = crate::source::binding_name(system, nodes, p)?;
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
                if let Some(pname) = crate::source::symbol(system, nodes, pn)?
                    && Self::is_ptr_type(system, nodes, ty)?
                    && let Some(id) = pass.intern(pname, crate::source::span(system, nodes, pn)?)
                {
                    pass.graph.class[id] = SpatialClass::Single;
                    if attr_map != NO_NODE {
                        if crate::source::lookup(system, nodes, attr_map, b":counted-by")? != NO_NODE
                            || crate::source::lookup(system, nodes, attr_map, b":sized-by")? != NO_NODE
                        {
                            pass.graph.class[id] = SpatialClass::Buffer;
                        }
                        if crate::source::lookup(system, nodes, attr_map, b":itype")? != NO_NODE
                            || crate::source::lookup(system, nodes, attr_map, b":quarantine")? != NO_NODE
                            || crate::source::lookup(system, nodes, attr_map, b":bounds-boundary")?
                                != NO_NODE
                        {
                            pass.graph.mark_itype_boundary(id);
                        }
                    }
                }
                p = after;
            }
        }
        let ret = next(system, nodes, params)?;
        let mut body = if ret != NO_NODE {
            next(system, nodes, ret)?
        } else {
            NO_NODE
        };
        while body != NO_NODE {
            pass.walk(system, nodes, body, false, 0)?;
            body = next(system, nodes, body)?;
        }
        pass.graph.solve();
        Ok(pass)
    }

    fn walk(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: u32,
        in_boundary: bool,
        depth: u32,
    ) -> Result<(), Error> {
        if node == NO_NODE || depth > 128 {
            return Ok(());
        }
        let h = match head(system, nodes, node)? {
            Some(h) => h,
            None => return Ok(()),
        };
        let w = h.get();
        if w == b"unsafe" {
            let mut c = child(system, nodes, node, 1)?;
            while c != NO_NODE {
                self.walk(system, nodes, c, true, depth + 1)?;
                c = next(system, nodes, c)?;
            }
            return Ok(());
        }
        if w == b"let" {
            let bindings = child(system, nodes, node, 1)?;
            if is_vector(system, nodes, bindings)? {
                let mut b = get(system, nodes, bindings)?.first;
                while b != NO_NODE {
                    let (bn, _) = crate::source::binding_name(system, nodes, b)?;
                    let val = next(system, nodes, b)?;
                    if val == NO_NODE {
                        break;
                    }
                    self.walk(system, nodes, val, in_boundary, depth + 1)?;
                    if let Some(vname) = crate::source::symbol(system, nodes, bn)? {
                        let sp = crate::source::span(system, nodes, val)?;
                        if Self::is_wild_cast(system, nodes, val)? {
                            if let Some(id) = self.intern(vname, sp) {
                                self.graph.mark_wild(id);
                                if in_boundary {
                                    self.graph.mark_itype_boundary(id);
                                }
                            }
                        } else if let Some(src) = crate::source::symbol(system, nodes, val)?
                            && let Some(src_id) = self.find(&src)
                            && let Some(dst_id) = self.intern(vname, sp)
                        {
                            if in_boundary {
                                self.graph.mark_itype_boundary(dst_id);
                            }
                            self.graph.add_flow(src_id, dst_id);
                        } else if let Some(vh) = head(system, nodes, val)? {
                            let vw = vh.get();
                            if vw == b"the" {
                                let ty = child(system, nodes, val, 1)?;
                                if Self::is_ptr_type(system, nodes, ty)?
                                    && let Some(id) = self.intern(vname, sp)
                                {
                                    self.graph.class[id] = SpatialClass::Single;
                                    if in_boundary {
                                        self.graph.mark_itype_boundary(id);
                                    }
                                    let inner = child(system, nodes, val, 2)?;
                                    if let Some(s) = crate::source::symbol(system, nodes, inner)?
                                        && let Some(sid) = self.find(&s)
                                    {
                                        self.graph.add_flow(sid, id);
                                    }
                                }
                            } else if vw == b"ptr-add" || vw == b"offset" || vw == b"subslice" {
                                let base = child(system, nodes, val, 1)?;
                                if let Some(id) = self.intern(vname, sp) {
                                    self.graph.class[id] = SpatialClass::Buffer;
                                    if let Some(s) = crate::source::symbol(system, nodes, base)?
                                        && let Some(sid) = self.find(&s)
                                    {
                                        self.graph.class[sid] = SpatialClass::Buffer;
                                        self.graph.add_flow(sid, id);
                                    }
                                }
                            } else if (vw == b"quarantine" || vw == b"itype-cast")
                                && let Some(id) = self.intern(vname, sp)
                            {
                                self.graph.mark_itype_boundary(id);
                                let arg = child(system, nodes, val, 1)?;
                                if let Some(s) = crate::source::symbol(system, nodes, arg)?
                                    && let Some(sid) = self.find(&s)
                                {
                                    self.graph.add_flow(sid, id);
                                }
                            }
                        }
                    }
                    b = next(system, nodes, val)?;
                }
            }
            let mut body = next(system, nodes, bindings)?;
            while body != NO_NODE {
                self.walk(system, nodes, body, in_boundary, depth + 1)?;
                body = next(system, nodes, body)?;
            }
            return Ok(());
        }
        if w == b"index" || w == b"ptr-add" || w == b"offset" {
            let p = child(system, nodes, node, 1)?;
            if let Some(s) = crate::source::symbol(system, nodes, p)?
                && let Some(id) = self.find(&s)
            {
                self.graph.class[id] = SpatialClass::Buffer;
            }
        } else if w == b"deref" {
            let p = child(system, nodes, node, 1)?;
            if let Some(s) = crate::source::symbol(system, nodes, p)?
                && let Some(id) = self.find(&s)
            {
                self.graph.class[id] = self.graph.class[id].join(SpatialClass::Single);
            }
        } else if w == b"set!" {
            let lhs = child(system, nodes, node, 1)?;
            let rhs = child(system, nodes, node, 2)?;
            if let (Some(ls), Some(rs)) = (
                crate::source::symbol(system, nodes, lhs)?,
                crate::source::symbol(system, nodes, rhs)?,
            ) && let (Some(lid), Some(rid)) = (self.find(&ls), self.find(&rs))
            {
                self.graph.add_flow(rid, lid);
            }
        }
        let mut c = child(system, nodes, node, 1)?;
        while c != NO_NODE {
            self.walk(system, nodes, c, in_boundary, depth + 1)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }
}

/// Non-lexical last-use lease shortening and origin-inferred view diagnostics (`INF-009`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NllIssueKind {
    MutationWhileLeased,
    LocalViewEscape,
    OriginCeilingMismatch,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NllIssue {
    pub kind: NllIssueKind,
    pub holder: crate::text::Name,
    pub origin_local: crate::text::Name,
    pub span: cap_common::lisp::span::Span,
}

#[derive(Clone, Copy)]
struct NllVar {
    name: crate::text::Name,
    is_local: bool,
    is_view: bool,
    /// Bitmask of variable indices in `NllLeasePass::vars` that this view originates from.
    origins: u64,
    last_use_step: u32,
}

pub struct NllLeasePass {
    vars: [NllVar; MAX_VARS],
    var_count: usize,
    /// Explicit origin ceiling mask from `{:from [a b]}` or `{:origin-ceiling [a b]}` if present.
    explicit_ceiling: u64,
    has_explicit_ceiling: bool,
    step: u32,
    pub issues: [NllIssue; 16],
    pub issue_count: usize,
}

impl NllLeasePass {
    pub fn new() -> NllLeasePass {
        let zspan = cap_common::lisp::span::Span::new(
            0,
            cap_common::lisp::position::Position::new(),
            0,
        );
        NllLeasePass {
            vars: [NllVar {
                name: crate::text::Name::new(),
                is_local: false,
                is_view: false,
                origins: 0,
                last_use_step: 0,
            }; MAX_VARS],
            var_count: 0,
            explicit_ceiling: 0,
            has_explicit_ceiling: false,
            step: 0,
            issues: [NllIssue {
                kind: NllIssueKind::LocalViewEscape,
                holder: crate::text::Name::new(),
                origin_local: crate::text::Name::new(),
                span: zspan,
            }; 16],
            issue_count: 0,
        }
    }

    fn add_var(&mut self, name: crate::text::Name, is_local: bool, is_view: bool, origins: u64) -> Option<usize> {
        let mut i = 0;
        while i < self.var_count {
            if self.vars[i].name == name {
                self.vars[i].is_view = is_view;
                self.vars[i].origins = origins;
                return Some(i);
            }
            i += 1;
        }
        if self.var_count >= MAX_VARS {
            return None;
        }
        let id = self.var_count;
        self.vars[id] = NllVar {
            name,
            is_local,
            is_view,
            origins,
            last_use_step: 0,
        };
        self.var_count += 1;
        Some(id)
    }

    fn find_var(&self, name: &crate::text::Name) -> Option<usize> {
        let mut i = 0;
        while i < self.var_count {
            if self.vars[i].name == *name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn push_issue(
        &mut self,
        kind: NllIssueKind,
        holder: crate::text::Name,
        origin_local: crate::text::Name,
        sp: cap_common::lisp::span::Span,
    ) {
        if self.issue_count < 16 {
            self.issues[self.issue_count] = NllIssue {
                kind,
                holder,
                origin_local,
                span: sp,
            };
            self.issue_count += 1;
        }
    }

    /// Analyse a canonical CAP LISP `(defn ...)` for non-lexical last-use lease shortening
    /// and origin-inferred view diagnostics (`INF-009`).
    pub fn analyse_function(system: &mut System, nodes: &mut Nodes) -> Result<NllLeasePass, Error> {
        let mut pass = NllLeasePass::new();
        if !headed(system, nodes, 0, b"defn")? {
            return Ok(pass);
        }
        let name_node = child(system, nodes, 0, 1)?;
        let mut at = next(system, nodes, name_node)?;
        let mut fn_attrs = NO_NODE;
        if is_map(system, nodes, at)? {
            fn_attrs = at;
            at = next(system, nodes, at)?;
        }
        let params = at;
        if is_vector(system, nodes, params)? {
            let mut p = get(system, nodes, params)?.first;
            while p != NO_NODE {
                let (pn, _) = crate::source::binding_name(system, nodes, p)?;
                let ty = next(system, nodes, p)?;
                if ty == NO_NODE {
                    break;
                }
                let mut after = next(system, nodes, ty)?;
                if after != NO_NODE && is_map(system, nodes, after)? {
                    after = next(system, nodes, after)?;
                }
                if let Some(pname) = crate::source::symbol(system, nodes, pn)?
                    && let Some(id) = pass.add_var(pname, false, false, 0)
                {
                    pass.vars[id].origins = 1u64 << id;
                }
                p = after;
            }
        }
        if fn_attrs != NO_NODE {
            let from_node = {
                let f = crate::source::lookup(system, nodes, fn_attrs, b":from")?;
                if f != NO_NODE {
                    f
                } else {
                    crate::source::lookup(system, nodes, fn_attrs, b":origin-ceiling")?
                }
            };
            if from_node != NO_NODE {
                pass.has_explicit_ceiling = true;
                if is_vector(system, nodes, from_node)? {
                    let mut item = get(system, nodes, from_node)?.first;
                    while item != NO_NODE {
                        if let Some(s) = crate::source::symbol(system, nodes, item)?
                            && let Some(vid) = pass.find_var(&s)
                        {
                            pass.explicit_ceiling |= 1u64 << vid;
                        }
                        item = next(system, nodes, item)?;
                    }
                } else if let Some(s) = crate::source::symbol(system, nodes, from_node)?
                    && let Some(vid) = pass.find_var(&s)
                {
                    pass.explicit_ceiling |= 1u64 << vid;
                }
            }
        }
        let ret = next(system, nodes, params)?;
        let first_body = if ret != NO_NODE {
            next(system, nodes, ret)?
        } else {
            NO_NODE
        };

        // Pass 1: collect bindings, infer origins, and record each variable's exact last-use step.
        pass.step = 0;
        let mut cur = first_body;
        while cur != NO_NODE {
            pass.collect_uses(system, nodes, cur, 0)?;
            cur = next(system, nodes, cur)?;
        }

        // Pass 2: walk statements in execution order enforcing:
        // - Mutations to `x` are ALLOWED once every active lease on `x` has passed its `last_use_step`!
        // - Mutations to `x` BEFORE a lease holder's `last_use_step` are REJECTED!
        // - Returning a view whose inferred origin set contains a local binding is REJECTED with that local named!
        pass.step = 0;
        let mut active_leases: u64 = 0;
        let mut cur = first_body;
        let mut last_expr = NO_NODE;
        while cur != NO_NODE {
            pass.check_stmts(system, nodes, cur, &mut active_leases, 0)?;
            last_expr = cur;
            cur = next(system, nodes, cur)?;
        }
        if last_expr != NO_NODE {
            pass.check_return_expr(system, nodes, last_expr)?;
        }
        Ok(pass)
    }

    fn infer_expr_origins(&self, system: &mut System, nodes: &mut Nodes, expr: u32) -> Result<(bool, u64), Error> {
        if expr == NO_NODE {
            return Ok((false, 0));
        }
        if let Some(s) = crate::source::symbol(system, nodes, expr)? {
            if let Some(id) = self.find_var(&s) {
                let origins = if self.vars[id].is_view {
                    self.vars[id].origins
                } else {
                    0
                };
                return Ok((self.vars[id].is_view, origins));
            }
            return Ok((false, 0));
        }
        let h = match head(system, nodes, expr)? {
            Some(h) => h,
            None => return Ok((false, 0)),
        };
        let w = h.get();
        if w == b"borrow" || w == b"borrow-mut" || w == b"addr-of" || w == b"subslice" {
            let arg = child(system, nodes, expr, 1)?;
            if let Some(s) = crate::source::symbol(system, nodes, arg)?
                && let Some(id) = self.find_var(&s)
            {
                let mask = if self.vars[id].origins != 0 {
                    self.vars[id].origins | (1u64 << id)
                } else {
                    1u64 << id
                };
                return Ok((true, mask));
            }
            return Ok((true, 0));
        }
        if w == b"if" {
            let t = child(system, nodes, expr, 2)?;
            let e = child(system, nodes, expr, 3)?;
            let (vt, ot) = self.infer_expr_origins(system, nodes, t)?;
            let (ve, oe) = self.infer_expr_origins(system, nodes, e)?;
            let ot = if vt { ot } else { 0 };
            let oe = if ve { oe } else { 0 };
            return Ok((vt || ve, ot | oe));
        }
        if w == b"the" {
            let inner = child(system, nodes, expr, 2)?;
            return self.infer_expr_origins(system, nodes, inner);
        }
        Ok((false, 0))
    }

    fn mark_uses_in(&mut self, system: &mut System, nodes: &mut Nodes, node: u32, step: u32, depth: u32) -> Result<(), Error> {
        if node == NO_NODE || depth > 128 {
            return Ok(());
        }
        if let Some(s) = crate::source::symbol(system, nodes, node)? {
            if let Some(id) = self.find_var(&s)
                && step > self.vars[id].last_use_step
            {
                self.vars[id].last_use_step = step;
            }
            return Ok(());
        }
        let n = get(system, nodes, node)?;
        let mut c = n.first;
        while c != NO_NODE {
            self.mark_uses_in(system, nodes, c, step, depth + 1)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    fn collect_uses(&mut self, system: &mut System, nodes: &mut Nodes, node: u32, depth: u32) -> Result<(), Error> {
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
                    let (bn, _) = crate::source::binding_name(system, nodes, b)?;
                    let val = next(system, nodes, b)?;
                    if val == NO_NODE {
                        break;
                    }
                    self.step += 1;
                    let cur_step = self.step;
                    self.mark_uses_in(system, nodes, val, cur_step, 0)?;
                    let (is_view, origins) = self.infer_expr_origins(system, nodes, val)?;
                    if let Some(vname) = crate::source::symbol(system, nodes, bn)?
                        && let Some(id) = self.add_var(vname, true, is_view, origins)
                        && !is_view
                        && origins == 0
                    {
                        self.vars[id].origins = 1u64 << id;
                    }
                    b = next(system, nodes, val)?;
                }
            }
            let mut body = next(system, nodes, bindings)?;
            while body != NO_NODE {
                self.collect_uses(system, nodes, body, depth + 1)?;
                body = next(system, nodes, body)?;
            }
            return Ok(());
        }
        self.step += 1;
        let cur_step = self.step;
        self.mark_uses_in(system, nodes, node, cur_step, 0)
    }

    fn check_return_expr(&mut self, system: &mut System, nodes: &mut Nodes, expr: u32) -> Result<(), Error> {
        if expr == NO_NODE {
            return Ok(());
        }
        if let Some(h) = head(system, nodes, expr)?
            && h.is(b"let")
        {
            let bindings = child(system, nodes, expr, 1)?;
            let mut body = next(system, nodes, bindings)?;
            let mut last = NO_NODE;
            while body != NO_NODE {
                last = body;
                body = next(system, nodes, body)?;
            }
            return self.check_return_expr(system, nodes, last);
        }
        let (is_view, origins) = self.infer_expr_origins(system, nodes, expr)?;
        if !is_view || origins == 0 {
            return Ok(());
        }
        let sp = crate::source::span(system, nodes, expr)?;
        let mut i = 0;
        while i < self.var_count {
            if origins & (1u64 << i) != 0 && self.vars[i].is_local && !self.vars[i].is_view {
                let holder = match crate::source::symbol(system, nodes, expr)? {
                    Some(s) => s,
                    None => self.vars[i].name,
                };
                self.push_issue(NllIssueKind::LocalViewEscape, holder, self.vars[i].name, sp);
                return Ok(());
            }
            i += 1;
        }
        if self.has_explicit_ceiling && (origins & !self.explicit_ceiling) != 0 {
            let extra = (origins & !self.explicit_ceiling).trailing_zeros() as usize;
            if extra < self.var_count {
                let holder = match crate::source::symbol(system, nodes, expr)? {
                    Some(s) => s,
                    None => self.vars[extra].name,
                };
                self.push_issue(
                    NllIssueKind::OriginCeilingMismatch,
                    holder,
                    self.vars[extra].name,
                    sp,
                );
            }
        }
        Ok(())
    }

    fn check_stmts(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: u32,
        active_leases: &mut u64,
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
                    let (bn, _) = crate::source::binding_name(system, nodes, b)?;
                    let val = next(system, nodes, b)?;
                    if val == NO_NODE {
                        break;
                    }
                    self.step += 1;
                    if let Some(vname) = crate::source::symbol(system, nodes, bn)?
                        && let Some(id) = self.find_var(&vname)
                        && self.vars[id].is_view
                    {
                        *active_leases |= 1u64 << id;
                    }
                    b = next(system, nodes, val)?;
                }
            }
            let mut body = next(system, nodes, bindings)?;
            while body != NO_NODE {
                self.check_stmts(system, nodes, body, active_leases, depth + 1)?;
                body = next(system, nodes, body)?;
            }
            return Ok(());
        }
        self.step += 1;
        let cur_step = self.step;
        // End any lease whose holder has already reached its last use BEFORE this statement!
        let mut i = 0;
        while i < self.var_count {
            if (*active_leases & (1u64 << i) != 0) && self.vars[i].last_use_step < cur_step {
                *active_leases &= !(1u64 << i);
            }
            i += 1;
        }
        if let Some(h) = head(system, nodes, node)? {
            let w = h.get();
            if w == b"return" {
                let arg = child(system, nodes, node, 1)?;
                return self.check_return_expr(system, nodes, arg);
            }
            if w == b"set!" {
                let target = child(system, nodes, node, 1)?;
                let mutated_name = if let Some(s) = crate::source::symbol(system, nodes, target)? {
                    Some(s)
                } else if let Some(th) = head(system, nodes, target)?
                    && (th.is(b"index") || th.is(b"deref") || th.is(b"field"))
                {
                    let base = child(system, nodes, target, 1)?;
                    crate::source::symbol(system, nodes, base)?
                } else {
                    None
                };
                if let Some(mname) = mutated_name
                    && let Some(mid) = self.find_var(&mname)
                {
                    let mut h_idx = 0;
                    while h_idx < self.var_count {
                        if (*active_leases & (1u64 << h_idx) != 0)
                            && h_idx != mid
                            && (self.vars[h_idx].origins & (1u64 << mid) != 0)
                            && self.vars[h_idx].last_use_step > cur_step
                        {
                            self.push_issue(
                                NllIssueKind::MutationWhileLeased,
                                self.vars[h_idx].name,
                                mname,
                                crate::source::span(system, nodes, node)?,
                            );
                        }
                        h_idx += 1;
                    }
                }
            }
        }
        Ok(())
    }

    pub fn inferred_origins_of(&self, name: &[u8]) -> u64 {
        let mut i = 0;
        while i < self.var_count {
            if self.vars[i].name.is(name) {
                return self.vars[i].origins;
            }
            i += 1;
        }
        0
    }
}
