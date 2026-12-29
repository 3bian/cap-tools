// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::error::Error;
use crate::source::binding_name;
use crate::source::child;
use crate::source::get;
use crate::source::head;
use crate::source::is_map;
use crate::source::is_vector;
use crate::source::next;
use crate::source::symbol;

use super::CandidateStub;
use super::FootprintRole;
use super::MAX_STUB_PARAMS;
use super::find_param;

/// Native CAP LISP bi-abductive footprint analyzer over unannotated `(defn ...)` forms.
pub struct BiAbduction {
    pub(super) reads: [bool; MAX_STUB_PARAMS],
    pub(super) writes: [bool; MAX_STUB_PARAMS],
    pub(super) freed_uncond: [bool; MAX_STUB_PARAMS],
    pub(super) freed_cond: [bool; MAX_STUB_PARAMS],
    pub(super) retained: [bool; MAX_STUB_PARAMS],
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

    pub(super) fn walk(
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
