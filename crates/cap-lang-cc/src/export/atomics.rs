// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::typing::atomics::{Op, spelling};
use crate::typing::fault::Fault;
use crate::typing::source::{
    binding_key, binding_name, child, enter_form, first, form_key_is, get, is_head, is_map, lisp,
    lookup, next, symbol,
};

use super::Export;

const SEQ: &[u8] = b"__ATOMIC_SEQ_CST";

impl Export {
    pub fn atomic_expression(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        w: &[u8],
        a: u32,
    ) -> Result<bool, Fault> {
        match w {
            b"atomic-load" => {
                let p = self.atomic_view(system, nodes, a)?;
                let target = if p != NO_NODE { p } else { a };
                let opt = next(system, nodes, a)?;
                let order = map_memory_order(system, nodes, opt)?;
                self.atomic_call(system, nodes, Op::Load, target, &[], 1, order)?;
                return Ok(true);
            }
            b"atomic-store" => {
                let p = self.atomic_view(system, nodes, a)?;
                let target = if p != NO_NODE { p } else { a };
                let val = next(system, nodes, a)?;
                let opt = next(system, nodes, val)?;
                let order = map_memory_order(system, nodes, opt)?;
                self.atomic_call(system, nodes, Op::Store, target, &[val], 1, order)?;
                return Ok(true);
            }
            b"atomic-rmw" => {
                let op_sym = symbol(system, nodes, a)?;
                let builtin = match op_sym {
                    Some(s) => rmw_builtin(s.get()),
                    None => b"__atomic_fetch_add",
                };
                let ptr_node = next(system, nodes, a)?;
                let p = self.atomic_view(system, nodes, ptr_node)?;
                let target = if p != NO_NODE { p } else { ptr_node };
                let val = next(system, nodes, ptr_node)?;
                let opt = next(system, nodes, val)?;
                let order = map_memory_order(system, nodes, opt)?;
                self.w(system, builtin)?;
                self.w(system, b"(")?;
                self.expression(system, nodes, target)?;
                self.w(system, b", ")?;
                self.expression(system, nodes, val)?;
                self.w(system, b", ")?;
                self.w(system, order)?;
                self.w(system, b")")?;
                return Ok(true);
            }
            b"atomic-fence" | b"compiler-fence" => {
                let order = if a == NO_NODE {
                    SEQ
                } else if is_map(system, nodes, a)? {
                    map_memory_order(system, nodes, a)?
                } else if let Some(s) = symbol(system, nodes, a)? {
                    c_memory_order(s.get())
                } else {
                    SEQ
                };
                self.w(
                    system,
                    if w == b"atomic-fence" {
                        b"__atomic_thread_fence("
                    } else {
                        b"__atomic_signal_fence("
                    },
                )?;
                self.w(system, order)?;
                self.w(system, b")")?;
                return Ok(true);
            }
            b"atomic-is-lock-free?" => {
                self.w(system, b"__atomic_is_lock_free(sizeof(")?;
                if let Some(s) = symbol(system, nodes, a)?
                    && self.base(s.get()).is_some()
                {
                    let empty = cap_infer::text::Text::new();
                    self.declare(system, nodes, a, &empty)?;
                } else {
                    self.expression(system, nodes, a)?;
                }
                self.w(system, b"), 0)")?;
                return Ok(true);
            }
            _ => {}
        }
        if w == b"field" && is_head(system, nodes, a, b"swap-vals!")? {
            let at = child(system, nodes, a, 1)?;
            let p = self.atomic_view(system, nodes, at)?;
            if p == NO_NODE {
                return Ok(false);
            }
            let f = next(system, nodes, at)?;
            let v = next(system, nodes, f)?;
            let opt = next(system, nodes, v)?;
            let order = map_memory_order(system, nodes, opt)?;
            let op = self.atomic_operator(system, nodes, f)?;
            self.atomic_call(system, nodes, Op::FetchThen(op), p, &[v], 1, order)?;
            return Ok(true);
        }
        if w == b"meta" {
            return self.plain_atomic(system, nodes, a);
        }
        if w == b"let" {
            return self.atomic_exchange(system, nodes, a);
        }
        if w == b"deref" && is_head(system, nodes, a, b"deref")? {
            let at = child(system, nodes, a, 1)?;
            let p = self.atomic_view(system, nodes, at)?;
            if p == NO_NODE {
                return Ok(false);
            }
            self.atomic_call(system, nodes, Op::Load, p, &[], 1, SEQ)?;
            return Ok(true);
        }
        let p = self.atomic_view(system, nodes, a)?;
        if p == NO_NODE {
            return Ok(false);
        }
        let b = next(system, nodes, a)?;
        match w {
            b"reset!" => {
                let opt = next(system, nodes, b)?;
                let order = map_memory_order(system, nodes, opt)?;
                self.atomic_call(system, nodes, Op::Store, p, &[b], 1, order)?;
            }
            b"reset-vals!" => {
                let opt = next(system, nodes, b)?;
                let order = map_memory_order(system, nodes, opt)?;
                self.atomic_call(system, nodes, Op::Exchange, p, &[b], 1, order)?;
            }
            b"swap!" => {
                let op = self.atomic_operator(system, nodes, b)?;
                let v = next(system, nodes, b)?;
                let opt = next(system, nodes, v)?;
                let order = map_memory_order(system, nodes, opt)?;
                self.atomic_call(system, nodes, Op::ThenFetch(op), p, &[v], 1, order)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn atomic_call(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        op: Op,
        p: u32,
        operands: &[u32],
        orders: usize,
        order: &[u8],
    ) -> Result<(), Fault> {
        self.w(system, spelling(op))?;
        self.w(system, b"(")?;
        self.expression(system, nodes, p)?;
        let mut i = 0;
        while i < operands.len() {
            self.w(system, b", ")?;
            self.expression(system, nodes, operands[i])?;
            i += 1;
        }
        i = 0;
        while i < orders {
            self.w(system, b", ")?;
            self.w(system, order)?;
            i += 1;
        }
        self.w(system, b")")
    }

    fn atomic_exchange(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        bindings: u32,
    ) -> Result<bool, Fault> {
        let element = first(system, nodes, bindings)?;
        let (name, _) = binding_name(system, nodes, element)?;
        let made = match symbol(system, nodes, name)? {
            Some(s) => s.get().starts_with(b"__cap_cas."),
            None => false,
        };
        if !made {
            return Ok(false);
        }
        let weak = binding_key(system, nodes, element, b":c/weak")? != NO_NODE;
        let by_pointer = binding_key(system, nodes, element, b":c/by-pointer")? != NO_NODE;
        let cas = next(system, nodes, element)?;
        if !is_head(system, nodes, cas, b"compare-and-set-vals!")? {
            return Ok(false);
        }
        let view = child(system, nodes, cas, 1)?;
        let read = next(system, nodes, view)?;
        if !is_head(system, nodes, read, b"deref")? {
            return Ok(false);
        }
        let e = child(system, nodes, read, 1)?;
        let p = self.atomic_view(system, nodes, view)?;
        if p == NO_NODE {
            return Ok(false);
        }
        let mut d = next(system, nodes, read)?;
        let op = if by_pointer && is_head(system, nodes, d, b"deref")? {
            d = child(system, nodes, d, 1)?;
            Op::CompareExchangeAt
        } else {
            Op::CompareExchange
        };
        self.w(system, spelling(op))?;
        self.w(system, b"(")?;
        self.expression(system, nodes, p)?;
        self.w(system, b", ")?;
        self.expression(system, nodes, e)?;
        self.w(system, b", ")?;
        self.expression(system, nodes, d)?;
        self.w(system, if weak { b", 1, " } else { b", 0, " })?;
        self.w(system, SEQ)?;
        self.w(system, b", ")?;
        self.w(system, SEQ)?;
        self.w(system, b")")?;
        Ok(true)
    }

    fn atomic_operator(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        f: u32,
    ) -> Result<&'static [u8], Fault> {
        let ops: [&'static [u8]; 5] = [b"add.wrap", b"sub.wrap", b"and", b"or", b"xor"];
        if let Some(s) = symbol(system, nodes, f)? {
            let mut i = 0;
            while i < ops.len() {
                if s.is(ops[i]) {
                    return Ok(ops[i]);
                }
                i += 1;
            }
        }
        Err(self.uncovered(&[b"an atom's `swap!` with an operator the `__atomic_*` builtins lack"]))
    }

    fn atomic_view(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        a: u32,
    ) -> Result<u32, Fault> {
        let mut s = match enter_form(system, nodes, a, b"cast")? {
            Some(s) => s,
            None => return Ok(NO_NODE),
        };
        let ty = match s.next_list(system, nodes).map_err(lisp)? {
            Some(t) => t,
            None => return Ok(NO_NODE),
        };
        let mut ts = match enter_form(system, nodes, ty, b"ptr")? {
            Some(ts) => ts,
            None => return Ok(NO_NODE),
        };
        let inner = match ts.next_list(system, nodes).map_err(lisp)? {
            Some(i) => i,
            None => return Ok(NO_NODE),
        };
        if !is_head(system, nodes, inner, b"atom")? {
            return Ok(NO_NODE);
        }
        Ok(match s.next_node(system, nodes).map_err(lisp)? {
            Some(v) => v,
            None => NO_NODE,
        })
    }

    pub(crate) fn plain_atomic(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        meta: u32,
    ) -> Result<bool, Fault> {
        let e = next(system, nodes, meta)?;
        let wrapper = get(system, nodes, meta)?.parent;
        if !form_key_is(system, nodes, wrapper, b":atom/call", b":generic")? {
            return Ok(false);
        }
        let place = child(system, nodes, e, 1)?;
        if is_head(system, nodes, e, b"deref")? {
            self.expression(system, nodes, place)?;
            return Ok(true);
        }
        if !is_head(system, nodes, e, b"reset!")? {
            return Ok(false);
        }
        self.w(system, b"(")?;
        self.expression(system, nodes, place)?;
        self.w(system, b" = ")?;
        let v = next(system, nodes, place)?;
        self.expression(system, nodes, v)?;
        self.w(system, b")")?;
        Ok(true)
    }
}

fn c_memory_order(kw: &[u8]) -> &'static [u8] {
    match kw {
        b":relaxed" | b"relaxed" => b"__ATOMIC_RELAXED",
        b":acquire" | b"acquire" => b"__ATOMIC_ACQUIRE",
        b":release" | b"release" => b"__ATOMIC_RELEASE",
        b":acq-rel" | b"acq-rel" | b":acq_rel" => b"__ATOMIC_ACQ_REL",
        _ => SEQ,
    }
}

fn map_memory_order(
    system: &mut System,
    nodes: &mut Nodes,
    map: u32,
) -> Result<&'static [u8], Fault> {
    if map == NO_NODE || !is_map(system, nodes, map)? {
        return Ok(SEQ);
    }
    let mut v = lookup(system, nodes, map, b":order")?;
    if v == NO_NODE {
        v = lookup(system, nodes, map, b":rust/ordering")?;
    }
    if let Some(s) = symbol(system, nodes, v)? {
        return Ok(c_memory_order(s.get()));
    }
    Ok(SEQ)
}

fn rmw_builtin(kw: &[u8]) -> &'static [u8] {
    match kw {
        b":add" | b"add.wrap" => b"__atomic_fetch_add",
        b":sub" | b"sub.wrap" => b"__atomic_fetch_sub",
        b":and" | b"and" => b"__atomic_fetch_and",
        b":nand" => b"__atomic_fetch_nand",
        b":or" | b"or" => b"__atomic_fetch_or",
        b":xor" | b"xor" => b"__atomic_fetch_xor",
        b":max" | b":umax" => b"__atomic_fetch_max",
        b":min" | b":umin" => b"__atomic_fetch_min",
        _ => b"__atomic_fetch_add",
    }
}
