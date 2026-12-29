// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::system::system::System;

use crate::error::Error;
use crate::source::binding_name;
use crate::source::child;
use crate::source::get;
use crate::source::head;
use crate::source::is_map;
use crate::source::is_vector;
use crate::source::next;
use crate::source::span;
use crate::source::symbol;
use crate::text::Name;
use crate::text::Text;

use super::MAX_REGION_ALLOCS;
use super::MAX_SCOPES;
use super::NO_ALLOC;
use super::NO_SCOPE;
use super::RegionAlloc;
use super::RegionScope;
use super::ScopeInfo;
use super::UnwindHazard;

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
    pub(super) var_names: [Name; 64],
    pub(super) var_alloc: [usize; 64],
    pub(super) var_count: usize,
    pub(super) active_explicit_regions: u32,
    pub(super) active_drops: u32,
}

impl RegionSynth {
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

    pub(super) fn bind_var(&mut self, name: Name, alloc_idx: usize) {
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

    pub(super) fn is_alloc_expr(system: &mut System, nodes: &mut Nodes, expr: u32) -> Result<bool, Error> {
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

    pub(super) fn lca(&self, mut a: u32, mut b: u32) -> u32 {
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

    pub(super) fn lookup_var(&self, name: &Name) -> Option<usize> {
        let mut i = 0;
        while i < self.var_count {
            if self.var_names[i] == *name && self.var_alloc[i] != NO_ALLOC {
                return Some(self.var_alloc[i]);
            }
            i += 1;
        }
        None
    }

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

    pub(super) fn note_effect(&mut self, alloc_idx: usize, scope: u32, is_write: bool) {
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

    pub(super) fn note_escape_global(&mut self, alloc_idx: usize) {
        if alloc_idx < self.alloc_count {
            self.allocs[alloc_idx].escapes_global = true;
            self.allocs[alloc_idx].target_scope = RegionScope::Static;
        }
    }

    pub(super) fn note_escape_return(&mut self, alloc_idx: usize) {
        if alloc_idx < self.alloc_count {
            self.allocs[alloc_idx].escapes_return = true;
            if self.allocs[alloc_idx].target_scope != RegionScope::Static {
                self.allocs[alloc_idx].target_scope = RegionScope::Caller;
            }
        }
    }

    pub(super) fn push_scope(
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

    pub(super) fn walk(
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
}
