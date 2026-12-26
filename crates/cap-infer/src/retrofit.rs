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
