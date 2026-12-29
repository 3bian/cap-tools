// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::error::Error;
use crate::source::child;
use crate::source::get;
use crate::source::head;
use crate::source::headed;
use crate::source::is_map;
use crate::source::is_vector;
use crate::source::next;

use super::MAX_VARS;
use super::PointerKind;
use super::SpatialClass;
use super::WildnessGraph;

/// Live LISP-direct `WildnessGraph` analysis over a canonical CAP LISP `(defn ...)`.
pub struct WildnessPass {
    pub function: crate::text::Name,
    pub names: [crate::text::Name; MAX_VARS],
    pub spans: [cap_common::lisp::span::Span; MAX_VARS],
    pub graph: WildnessGraph,
    pub count: usize,
}

impl WildnessPass {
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

    pub(super) fn find(&self, name: &crate::text::Name) -> Option<usize> {
        let mut i = 0;
        while i < self.count {
            if self.names[i] == *name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub(super) fn intern(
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

    pub(super) fn is_ptr_type(system: &mut System, nodes: &mut Nodes, ty: u32) -> Result<bool, Error> {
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

    pub(super) fn is_wild_cast(system: &mut System, nodes: &mut Nodes, expr: u32) -> Result<bool, Error> {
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

    pub(super) fn walk(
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
