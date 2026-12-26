// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Tofte-Talpin store-effect lexical arena synthesis (`(with-region r0 ...)`)
//! and native CAP LISP bi-abductive candidate contract stub discovery tagged
//! `:assurance :bug-finding` (`RETRO-020`, `INF-011`, `INF-TST-005`, `INF-015`).

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::system::system::System;

use crate::error::Error;
use crate::source::{binding_name, child, get, head, is_map, is_vector, next, span, symbol};
use crate::text::{Name, Text};

pub const MAX_SCOPES: usize = 64;
pub const MAX_REGION_ALLOCS: usize = 32;
pub const MAX_STUB_PARAMS: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RegionScope {
    Local(u32),
    Caller,
    Static,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ScopeInfo {
    pub id: u32,
    pub parent: u32,
    pub node: u32,
    pub depth: u32,
    pub is_loop: bool,
    pub has_unwind: bool,
    pub is_explicit_region: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RegionAlloc {
    pub var: Name,
    pub alloc_node: u32,
    pub alloc_scope: u32,
    pub target_scope: RegionScope,
    pub region_id: u32,
    pub has_read_effect: bool,
    pub has_write_effect: bool,
    pub escapes_return: bool,
    pub escapes_global: bool,
    pub unwind_bypassed: bool,
    pub span: Span,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct UnwindHazard {
    pub unwind_node: u32,
    pub span: Span,
    pub target_name: Name,
    pub bypasses_region: bool,
    pub bypasses_drop: bool,
}

/// Tofte-Talpin store-effect lexical region synthesizer directly on CAP LISP `Nodes`.
pub struct RegionSynth {
    pub function_name: Name,
    pub scopes: [ScopeInfo; MAX_SCOPES],
    pub scope_count: usize,
    pub allocs: [RegionAlloc; MAX_REGION_ALLOCS],
    pub alloc_count: usize,
    pub hazards: [UnwindHazard; 16],
    pub hazard_count: usize,
    pub region_count: u32,
    var_names: [Name; 64],
    var_alloc: [usize; 64],
    var_count: usize,
    active_explicit_regions: u32,
    active_drops: u32,
}

const NO_ALLOC: usize = usize::MAX;
const NO_SCOPE: u32 = u32::MAX;

impl RegionSynth {
    pub fn new() -> RegionSynth {
        let dummy_scope = ScopeInfo {
            id: 0,
            parent: NO_SCOPE,
            node: NO_NODE,
            depth: 0,
            is_loop: false,
            has_unwind: false,
            is_explicit_region: false,
        };
        let dummy_alloc = RegionAlloc {
            var: Name::new(),
            alloc_node: NO_NODE,
            alloc_scope: 0,
            target_scope: RegionScope::Local(0),
            region_id: 0,
            has_read_effect: false,
            has_write_effect: false,
            escapes_return: false,
            escapes_global: false,
            unwind_bypassed: false,
            span: Span::new(0, Position::new(), 0),
        };
        let dummy_hazard = UnwindHazard {
            unwind_node: NO_NODE,
            span: Span::new(0, Position::new(), 0),
            target_name: Name::new(),
            bypasses_region: false,
            bypasses_drop: false,
        };
        RegionSynth {
            function_name: Name::new(),
            scopes: [dummy_scope; MAX_SCOPES],
            scope_count: 0,
            allocs: [dummy_alloc; MAX_REGION_ALLOCS],
            alloc_count: 0,
            hazards: [dummy_hazard; 16],
            hazard_count: 0,
            region_count: 0,
            var_names: [Name::new(); 64],
            var_alloc: [NO_ALLOC; 64],
            var_count: 0,
            active_explicit_regions: 0,
            active_drops: 0,
        }
    }

    fn push_scope(
        &mut self,
        parent: u32,
        node: u32,
        is_loop: bool,
        is_explicit_region: bool,
    ) -> u32 {
        if self.scope_count >= MAX_SCOPES {
            return if parent == NO_SCOPE { 0 } else { parent };
        }
        let id = self.scope_count as u32;
        let depth = if parent == NO_SCOPE {
            0
        } else {
            self.scopes[parent as usize].depth + 1
        };
        self.scopes[self.scope_count] = ScopeInfo {
            id,
            parent,
            node,
            depth,
            is_loop,
            has_unwind: false,
            is_explicit_region,
        };
        self.scope_count += 1;
        id
    }

    fn lca(&self, mut a: u32, mut b: u32) -> u32 {
        if a == NO_SCOPE {
            return b;
        }
        if b == NO_SCOPE {
            return a;
        }
        while a != b {
            let da = self.scopes[a as usize].depth;
            let db = self.scopes[b as usize].depth;
            if da > db {
                a = self.scopes[a as usize].parent;
            } else if db > da {
                b = self.scopes[b as usize].parent;
            } else {
                a = self.scopes[a as usize].parent;
                b = self.scopes[b as usize].parent;
            }
            if a == NO_SCOPE || b == NO_SCOPE {
                return 0;
            }
        }
        a
    }

    fn bind_var(&mut self, name: Name, alloc_idx: usize) {
        let mut i = 0;
        while i < self.var_count {
            if self.var_names[i] == name {
                self.var_alloc[i] = alloc_idx;
                return;
            }
            i += 1;
        }
        if self.var_count < 64 {
            self.var_names[self.var_count] = name;
            self.var_alloc[self.var_count] = alloc_idx;
            self.var_count += 1;
        }
    }

    fn lookup_var(&self, name: &Name) -> Option<usize> {
        let mut i = 0;
        while i < self.var_count {
            if self.var_names[i] == *name && self.var_alloc[i] != NO_ALLOC {
                return Some(self.var_alloc[i]);
            }
            i += 1;
        }
        None
    }

    fn note_effect(&mut self, alloc_idx: usize, scope: u32, is_write: bool) {
        if alloc_idx >= self.alloc_count {
            return;
        }
        if is_write {
            self.allocs[alloc_idx].has_write_effect = true;
        } else {
            self.allocs[alloc_idx].has_read_effect = true;
        }
        if let RegionScope::Local(cur) = self.allocs[alloc_idx].target_scope {
            let widened = self.lca(cur, scope);
            self.allocs[alloc_idx].target_scope = RegionScope::Local(widened);
        }
    }

    fn note_escape_return(&mut self, alloc_idx: usize) {
        if alloc_idx < self.alloc_count {
            self.allocs[alloc_idx].escapes_return = true;
            if self.allocs[alloc_idx].target_scope != RegionScope::Static {
                self.allocs[alloc_idx].target_scope = RegionScope::Caller;
            }
        }
    }

    fn note_escape_global(&mut self, alloc_idx: usize) {
        if alloc_idx < self.alloc_count {
            self.allocs[alloc_idx].escapes_global = true;
            self.allocs[alloc_idx].target_scope = RegionScope::Static;
        }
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

    pub fn analyse_function(
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<RegionSynth, Error> {
        let mut synth = RegionSynth::new();
        let is_defn = match head(system, nodes, 0)? {
            Some(h) => h.is(b"defn"),
            None => false,
        };
        if !is_defn {
            return Ok(synth);
        }
        let name_node = child(system, nodes, 0, 1)?;
        if let Some(n) = symbol(system, nodes, name_node)? {
            synth.function_name = n;
        }
        let mut at = next(system, nodes, name_node)?;
        if is_map(system, nodes, at)? {
            at = next(system, nodes, at)?;
        }
        let params_node = at;
        let ret_node = next(system, nodes, params_node)?;
        let first_body = if ret_node != NO_NODE {
            next(system, nodes, ret_node)?
        } else {
            NO_NODE
        };

        let root_scope = synth.push_scope(NO_SCOPE, 0, false, false);
        let mut cur = first_body;
        let mut last = NO_NODE;
        while cur != NO_NODE {
            synth.walk(system, nodes, cur, root_scope, 0)?;
            last = cur;
            cur = next(system, nodes, cur)?;
        }
        if last != NO_NODE
            && let Some(s) = symbol(system, nodes, last)?
            && let Some(aidx) = synth.lookup_var(&s)
        {
            synth.note_escape_return(aidx);
        }

        // Assign compact lexical region IDs (`r0`, `r1`, ...) to non-escaping, non-bypassed local scopes.
        let mut scope_to_region = [NO_SCOPE; MAX_SCOPES];
        let mut i = 0;
        while i < synth.alloc_count {
            let a = synth.allocs[i];
            if let RegionScope::Local(sid) = a.target_scope {
                if synth.scopes[sid as usize].has_unwind || a.unwind_bypassed {
                    synth.allocs[i].unwind_bypassed = true;
                } else {
                    if scope_to_region[sid as usize] == NO_SCOPE {
                        scope_to_region[sid as usize] = synth.region_count;
                        synth.region_count += 1;
                    }
                    synth.allocs[i].region_id = scope_to_region[sid as usize];
                }
            }
            i += 1;
        }
        Ok(synth)
    }

    fn walk(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: u32,
        scope: u32,
        depth: u32,
    ) -> Result<(), Error> {
        if node == NO_NODE || depth > 128 {
            return Ok(());
        }
        if let Some(s) = symbol(system, nodes, node)? {
            if let Some(aidx) = self.lookup_var(&s) {
                self.note_effect(aidx, scope, false);
            }
            return Ok(());
        }
        let h = match head(system, nodes, node)? {
            Some(h) => h,
            None => return Ok(()),
        };
        let w = h.get();
        if w == b"with-region" {
            let rscope = self.push_scope(scope, node, false, true);
            self.active_explicit_regions += 1;
            let mut c = child(system, nodes, node, 2)?;
            while c != NO_NODE {
                self.walk(system, nodes, c, rscope, depth + 1)?;
                c = next(system, nodes, c)?;
            }
            self.active_explicit_regions -= 1;
            return Ok(());
        }
        if w == b"longjmp"
            || w == b"c/longjmp"
            || w == b"siglongjmp"
            || w == b"compartment-fault"
            || w == b"trap-unwind"
        {
            // Mark every enclosing scope as having a non-local unwind.
            let mut s = scope;
            while s != NO_SCOPE {
                self.scopes[s as usize].has_unwind = true;
                s = self.scopes[s as usize].parent;
            }
            let mut ai = 0;
            while ai < self.alloc_count {
                self.allocs[ai].unwind_bypassed = true;
                ai += 1;
            }
            if (self.active_explicit_regions > 0 || self.active_drops > 0 || self.alloc_count > 0)
                && self.hazard_count < 16
            {
                let tname = match Name::from(w) {
                    Some(n) => n,
                    None => Name::new(),
                };
                self.hazards[self.hazard_count] = UnwindHazard {
                    unwind_node: node,
                    span: span(system, nodes, node)?,
                    target_name: tname,
                    bypasses_region: self.active_explicit_regions > 0 || self.alloc_count > 0,
                    bypasses_drop: self.active_drops > 0,
                };
                self.hazard_count += 1;
            }
            return Ok(());
        }
        if w == b"drop" {
            self.active_drops += 1;
            let arg = child(system, nodes, node, 1)?;
            self.walk(system, nodes, arg, scope, depth + 1)?;
            return Ok(());
        }
        if w == b"while" || w == b"loop" {
            let loop_scope = self.push_scope(scope, node, true, false);
            let mut c = child(system, nodes, node, 1)?;
            while c != NO_NODE {
                self.walk(system, nodes, c, loop_scope, depth + 1)?;
                c = next(system, nodes, c)?;
            }
            return Ok(());
        }
        if w == b"let" {
            let let_scope = self.push_scope(scope, node, false, false);
            let bindings = child(system, nodes, node, 1)?;
            if is_vector(system, nodes, bindings)? {
                let mut b = get(system, nodes, bindings)?.first;
                while b != NO_NODE {
                    let (bn, _) = binding_name(system, nodes, b)?;
                    let val = next(system, nodes, b)?;
                    if val == NO_NODE {
                        break;
                    }
                    self.walk(system, nodes, val, let_scope, depth + 1)?;
                    if let Some(vname) = symbol(system, nodes, bn)? {
                        if Self::is_alloc_expr(system, nodes, val)? {
                            if self.alloc_count < MAX_REGION_ALLOCS {
                                let idx = self.alloc_count;
                                self.allocs[idx] = RegionAlloc {
                                    var: vname,
                                    alloc_node: val,
                                    alloc_scope: let_scope,
                                    target_scope: RegionScope::Local(let_scope),
                                    region_id: 0,
                                    has_read_effect: false,
                                    has_write_effect: false,
                                    escapes_return: false,
                                    escapes_global: false,
                                    unwind_bypassed: false,
                                    span: span(system, nodes, val)?,
                                };
                                self.alloc_count += 1;
                                self.bind_var(vname, idx);
                            }
                        } else if let Some(src) = symbol(system, nodes, val)?
                            && let Some(aidx) = self.lookup_var(&src)
                        {
                            self.bind_var(vname, aidx);
                        }
                    }
                    b = next(system, nodes, val)?;
                }
            }
            let mut body = next(system, nodes, bindings)?;
            while body != NO_NODE {
                self.walk(system, nodes, body, let_scope, depth + 1)?;
                body = next(system, nodes, body)?;
            }
            return Ok(());
        }
        if w == b"return" {
            let arg = child(system, nodes, node, 1)?;
            if let Some(s) = symbol(system, nodes, arg)?
                && let Some(aidx) = self.lookup_var(&s)
            {
                self.note_escape_return(aidx);
            }
            return self.walk(system, nodes, arg, scope, depth + 1);
        }
        if w == b"set!" {
            let target = child(system, nodes, node, 1)?;
            let val = child(system, nodes, node, 2)?;
            self.walk(system, nodes, val, scope, depth + 1)?;
            if let Some(th) = head(system, nodes, target)?
                && (th.is(b"index") || th.is(b"deref") || th.is(b"field"))
            {
                let base = child(system, nodes, target, 1)?;
                if let Some(bname) = symbol(system, nodes, base)?
                    && let Some(aidx) = self.lookup_var(&bname)
                {
                    self.note_effect(aidx, scope, true);
                } else if let Some(vname) = symbol(system, nodes, val)?
                    && let Some(aidx) = self.lookup_var(&vname)
                {
                    // Storing into deref/field of another object escapes local region.
                    self.note_escape_return(aidx);
                }
            } else if let Some(tname) = symbol(system, nodes, target)?
                && self.lookup_var(&tname).is_none()
                && let Some(vname) = symbol(system, nodes, val)?
                && let Some(aidx) = self.lookup_var(&vname)
            {
                // Assigning allocated pointer into global variable.
                self.note_escape_global(aidx);
            }
            return Ok(());
        }
        let mut c = child(system, nodes, node, 1)?;
        while c != NO_NODE {
            self.walk(system, nodes, c, scope, depth + 1)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    /// Emit explicit CAP LISP `(with-region r0 ...)` arena synthesis form for local regions.
    pub fn emit_with_region(&self, out: &mut Text) -> bool {
        if self.region_count == 0 {
            return false;
        }
        let mut emitted = false;
        let mut r = 0u32;
        while r < self.region_count {
            out.put(b"(with-region r");
            out.number(r as i64);
            out.put(b" {:scope :lexical, :allocs [");
            let mut first = true;
            let mut i = 0;
            while i < self.alloc_count {
                let a = self.allocs[i];
                if let RegionScope::Local(_) = a.target_scope
                    && !a.unwind_bypassed
                    && a.region_id == r
                {
                    if !first {
                        out.put(b" ");
                    }
                    first = false;
                    out.put(a.var.get());
                }
                i += 1;
            }
            out.put(b"]})");
            emitted = true;
            r += 1;
        }
        emitted
    }
}

/// Native CAP LISP bi-abductive footprint role (`RETRO-020`, `INF-011`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FootprintRole {
    Unused,
    Consumer,
    BorrowerRead,
    BorrowerWrite,
    Retainer,
    Unknown,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CandidateStub {
    pub function: Name,
    pub params: [Name; MAX_STUB_PARAMS],
    pub roles: [FootprintRole; MAX_STUB_PARAMS],
    pub param_count: usize,
    /// Always false: bi-abductive candidate stubs are NEVER auto-trusted as `:proven`.
    pub auto_trusted: bool,
}

impl CandidateStub {
    pub fn empty() -> CandidateStub {
        CandidateStub {
            function: Name::new(),
            params: [Name::new(); MAX_STUB_PARAMS],
            roles: [FootprintRole::Unused; MAX_STUB_PARAMS],
            param_count: 0,
            auto_trusted: false,
        }
    }

    /// Emit a reviewable CAP LISP candidate contract stub tagged `:assurance :bug-finding`.
    pub fn emit_stub(&self, out: &mut Text) {
        out.put(b"(declare ");
        out.put(self.function.get());
        out.put(b" {:assurance :bug-finding");
        let mut any_frees = false;
        let mut any_reads = false;
        let mut any_writes = false;
        let mut any_retains = false;
        let mut i = 0;
        while i < self.param_count {
            match self.roles[i] {
                FootprintRole::Consumer => any_frees = true,
                FootprintRole::BorrowerRead => any_reads = true,
                FootprintRole::BorrowerWrite => any_writes = true,
                FootprintRole::Retainer => any_retains = true,
                _ => {}
            }
            i += 1;
        }
        if any_frees {
            out.put(b", :frees [");
            let mut first = true;
            let mut k = 0;
            while k < self.param_count {
                if self.roles[k] == FootprintRole::Consumer {
                    if !first {
                        out.put(b" ");
                    }
                    first = false;
                    out.put(self.params[k].get());
                }
                k += 1;
            }
            out.put(b"]");
        }
        if any_reads {
            out.put(b", :reads [");
            let mut first = true;
            let mut k = 0;
            while k < self.param_count {
                if self.roles[k] == FootprintRole::BorrowerRead {
                    if !first {
                        out.put(b" ");
                    }
                    first = false;
                    out.put(self.params[k].get());
                }
                k += 1;
            }
            out.put(b"]");
        }
        if any_writes {
            out.put(b", :writes [");
            let mut first = true;
            let mut k = 0;
            while k < self.param_count {
                if self.roles[k] == FootprintRole::BorrowerWrite {
                    if !first {
                        out.put(b" ");
                    }
                    first = false;
                    out.put(self.params[k].get());
                }
                k += 1;
            }
            out.put(b"]");
        }
        if any_retains {
            out.put(b", :retains :some");
        } else {
            out.put(b", :retains :none");
        }
        out.put(b"} [");
        let mut k = 0;
        while k < self.param_count {
            if k > 0 {
                out.put(b", ");
            }
            out.put(self.params[k].get());
            out.put(b" (ptr u8)");
            k += 1;
        }
        out.put(b"] unit)");
    }
}

/// Native CAP LISP bi-abductive footprint analyzer over unannotated `(defn ...)` forms.
pub struct BiAbduction {
    reads: [bool; MAX_STUB_PARAMS],
    writes: [bool; MAX_STUB_PARAMS],
    freed_uncond: [bool; MAX_STUB_PARAMS],
    freed_cond: [bool; MAX_STUB_PARAMS],
    retained: [bool; MAX_STUB_PARAMS],
}

impl BiAbduction {
    pub fn discover(system: &mut System, nodes: &mut Nodes) -> Result<CandidateStub, Error> {
        let mut stub = CandidateStub::empty();
        let is_defn = match head(system, nodes, 0)? {
            Some(h) => h.is(b"defn"),
            None => false,
        };
        if !is_defn {
            return Ok(stub);
        }
        let name_node = child(system, nodes, 0, 1)?;
        if let Some(n) = symbol(system, nodes, name_node)? {
            stub.function = n;
        }
        let mut at = next(system, nodes, name_node)?;
        if is_map(system, nodes, at)? {
            at = next(system, nodes, at)?;
        }
        let params_node = at;
        if is_vector(system, nodes, params_node)? {
            let mut p = get(system, nodes, params_node)?.first;
            while p != NO_NODE && stub.param_count < MAX_STUB_PARAMS {
                let (pn, _) = binding_name(system, nodes, p)?;
                let ty = next(system, nodes, p)?;
                if ty == NO_NODE {
                    break;
                }
                let mut after = next(system, nodes, ty)?;
                if after != NO_NODE && is_map(system, nodes, after)? {
                    after = next(system, nodes, after)?;
                }
                if let Some(name) = symbol(system, nodes, pn)? {
                    let is_ptr = match head(system, nodes, ty)? {
                        Some(th) => {
                            th.is(b"ptr")
                                || th.is(b"cap")
                                || th.is(b"slice")
                                || th.is(b"slice-mut")
                        }
                        None => false,
                    };
                    if is_ptr {
                        stub.params[stub.param_count] = name;
                        stub.param_count += 1;
                    }
                }
                p = after;
            }
        }
        let ret_node = next(system, nodes, params_node)?;
        let first_body = if ret_node != NO_NODE {
            next(system, nodes, ret_node)?
        } else {
            NO_NODE
        };

        let mut ba = BiAbduction {
            reads: [false; MAX_STUB_PARAMS],
            writes: [false; MAX_STUB_PARAMS],
            freed_uncond: [false; MAX_STUB_PARAMS],
            freed_cond: [false; MAX_STUB_PARAMS],
            retained: [false; MAX_STUB_PARAMS],
        };
        let mut cur = first_body;
        let mut last = NO_NODE;
        while cur != NO_NODE {
            ba.walk(system, nodes, &stub, cur, false, 0)?;
            last = cur;
            cur = next(system, nodes, cur)?;
        }
        if last != NO_NODE
            && let Some(s) = symbol(system, nodes, last)?
            && let Some(idx) = find_param(&stub, &s)
        {
            ba.retained[idx] = true;
        }
        let mut i = 0;
        while i < stub.param_count {
            stub.roles[i] = if ba.freed_uncond[i] {
                FootprintRole::Consumer
            } else if ba.retained[i] {
                FootprintRole::Retainer
            } else if ba.freed_cond[i] {
                FootprintRole::Unknown
            } else if ba.writes[i] {
                FootprintRole::BorrowerWrite
            } else if ba.reads[i] {
                FootprintRole::BorrowerRead
            } else {
                FootprintRole::Unused
            };
            i += 1;
        }
        stub.auto_trusted = false;
        Ok(stub)
    }

    fn walk(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        stub: &CandidateStub,
        node: u32,
        conditional: bool,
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
        if w == b"c/free" || w == b"free" || w == b"drop" {
            let arg = child(system, nodes, node, 1)?;
            if let Some(s) = symbol(system, nodes, arg)?
                && let Some(idx) = find_param(stub, &s)
            {
                if conditional {
                    self.freed_cond[idx] = true;
                } else {
                    self.freed_uncond[idx] = true;
                }
            }
            return Ok(());
        }
        if w == b"set!" {
            let target = child(system, nodes, node, 1)?;
            let val = child(system, nodes, node, 2)?;
            self.walk(system, nodes, stub, val, conditional, depth + 1)?;
            if let Some(th) = head(system, nodes, target)?
                && (th.is(b"deref") || th.is(b"index") || th.is(b"field"))
            {
                let base = child(system, nodes, target, 1)?;
                if let Some(s) = symbol(system, nodes, base)?
                    && let Some(idx) = find_param(stub, &s)
                {
                    self.writes[idx] = true;
                }
            } else if let Some(vname) = symbol(system, nodes, val)?
                && let Some(idx) = find_param(stub, &vname)
            {
                self.retained[idx] = true;
            }
            return Ok(());
        }
        if w == b"deref" || w == b"index" {
            let base = child(system, nodes, node, 1)?;
            if let Some(s) = symbol(system, nodes, base)?
                && let Some(idx) = find_param(stub, &s)
            {
                self.reads[idx] = true;
            }
        }
        if w == b"return" {
            let arg = child(system, nodes, node, 1)?;
            if let Some(s) = symbol(system, nodes, arg)?
                && let Some(idx) = find_param(stub, &s)
            {
                self.retained[idx] = true;
            }
        }
        let next_cond = conditional || w == b"if" || w == b"when" || w == b"while";
        let mut c = child(system, nodes, node, 1)?;
        while c != NO_NODE {
            self.walk(system, nodes, stub, c, next_cond, depth + 1)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }
}

fn find_param(stub: &CandidateStub, name: &Name) -> Option<usize> {
    let mut i = 0;
    while i < stub.param_count {
        if stub.params[i] == *name {
            return Some(i);
        }
        i += 1;
    }
    None
}
