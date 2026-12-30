// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Capability-safe SROA / Mem2Reg (promoting non-escaping `(make Record ...)`
//! aggregates into whole scalar/capability `let` bindings without splitting
//! capabilities into integer halves, `L009`, `CAP-003`) and local straight-line
//! store-to-load forwarding / dead non-volatile store elimination preserving
//! `volatile-*` / secret-zeroing scrubs (`OPT-008`, `OPTC-012`).

use cap_common::facts::role::Role;
use cap_common::lisp::error::Error;
use cap_common::lisp::form_stream::FormStream;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::quote::Quote;
use cap_common::system::system::System;
use cap_common::text::words::{append, one_of};

use crate::barriers;
use crate::fold;
use crate::rules;
use crate::trace::Provenance;
use crate::tree::{self, Short};

use super::{SKIP, SourceOpt};

const MAX_DEPTH: u32 = 96;

const MAX_FIELDS: usize = 8;

const MAX_STORES: usize = 16;

#[derive(Clone, Copy)]
struct FieldSpec {
    field_name: Short,
    promoted: Short,
    init_node: u32,
}

#[derive(Clone, Copy)]
struct PendingStore {
    var: Short,
    stmt_node: u32,
    val_node: u32,
    val_is_literal: bool,
    val_is_pure: bool,
}

impl SourceOpt {
    fn local_dse_block(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        provenance: &mut Provenance,
        first_stmt: u32,
    ) -> Result<(), Error> {
        let mut pending = [PendingStore {
            var: Short::empty(),
            stmt_node: NO_NODE,
            val_node: NO_NODE,
            val_is_literal: false,
            val_is_pure: false,
        }; MAX_STORES];
        let mut count = 0usize;

        // Collect variables whose address is taken anywhere in this block (never forward/DSE).
        let mut escaped = [Short::empty(); 32];
        let mut escaped_count = 0usize;
        let mut scan = first_stmt;
        while scan != NO_NODE {
            collect_addressed(system, nodes, scan, &mut escaped, &mut escaped_count, 0)?;
            scan = tree::next(system, nodes, scan)?;
        }

        let mut at = first_stmt;
        while at != NO_NODE {
            if !self.can_fire() {
                break;
            }
            let next = tree::next(system, nodes, at)?;
            let n = nodes.get(system, at)?;
            if n.kind != Kind::List || n.bracket != Bracket::Round || n.first == NO_NODE {
                at = next;
                continue;
            }
            let h = tree::head(system, nodes, at)?;
            let hw = h.get();
            // Any control flow, volatile/scrub, fence, call, or barrier flushes straight-line tracking.
            if barriers::is_effect_barrier(hw)
                || one_of(hw, &SKIP)
                || hw == b"if"
                || hw == b"while"
                || hw == b"loop"
                || hw == b"match"
                || hw == b"switch"
                || hw == b"return"
                || hw == b"break"
                || hw == b"continue"
            {
                // Forward literal stores into simple `(return x)` before clearing.
                if hw == b"return" {
                    let arg = tree::child(system, nodes, at, 1)?;
                    if arg != NO_NODE && nodes.get(system, arg)?.kind == Kind::Symbol {
                        let nm = tree::text(system, nodes, arg)?;
                        if let Some(idx) = find_pending(&pending[..count], nm.get())
                            && pending[idx].val_is_literal
                            && self.can_fire()
                        {
                            let orig_id = nodes.get(system, arg)?.id;
                            let lit = tree::copy_atom(system, nodes, pending[idx].val_node, NO_NODE)?;
                            tree::replace(system, nodes, arg, lit)?;
                            provenance.made(system, nodes, lit, rules::DSE_FORWARD, orig_id)?;
                            provenance.fired(system, nodes, lit, rules::DSE_FORWARD)?;
                            self.fired += 1;
                        }
                    }
                }
                count = 0;
                at = next;
                continue;
            }

            if hw == b"set!" {
                let target = tree::child(system, nodes, at, 1)?;
                let val = tree::child(system, nodes, at, 2)?;
                if target != NO_NODE
                    && val != NO_NODE
                    && nodes.get(system, target)?.kind == Kind::Symbol
                {
                    let var = tree::text(system, nodes, target)?;
                    if !in_list(&escaped[..escaped_count], var.get()) {
                        // First, forward any pending literal into `val` if `val` reads a tracked var.
                        if count > 0 {
                            forward_literals_in_expr(
                                system,
                                nodes,
                                provenance,
                                val,
                                &pending[..count],
                                &mut self.fired,
                                self.bisect_limit,
                                0,
                            )?;
                        }
                        // Check whether `val` reads any pending variable (clears dead-store eligibility).
                        let mut i = 0;
                        while i < count {
                            if expr_mentions_symbol(system, nodes, val, pending[i].var.get(), 0)? {
                                // `pending[i]` was read before overwrite: keep it by replacing slot or removing.
                                if pending[i].var.get() == var.get() {
                                    // Self-read like `(set! x (add.wrap x 1))`: previous store is LIVE.
                                    pending[i].stmt_node = NO_NODE;
                                }
                            }
                            i += 1;
                        }
                        let val = tree::child(system, nodes, at, 2)?;
                        let is_lit = is_atom_literal(system, nodes, val)?;
                        let is_pure = is_pure_rhs(system, nodes, val, 0)?;
                        if let Some(idx) = find_pending(&pending[..count], var.get()) {
                            let prev = pending[idx];
                            if prev.stmt_node != NO_NODE
                                && prev.val_is_pure
                                && self.can_fire()
                            {
                                let prev_id = nodes.get(system, prev.stmt_node)?.id;
                                tree::remove(system, nodes, prev.stmt_node)?;
                                provenance.link(
                                    system,
                                    nodes,
                                    at,
                                    rules::DSE_FORWARD,
                                    prev_id,
                                    Role::Merged,
                                )?;
                                provenance.fired(system, nodes, at, rules::DSE_FORWARD)?;
                                self.fired += 1;
                            }
                            pending[idx] = PendingStore {
                                var,
                                stmt_node: at,
                                val_node: val,
                                val_is_literal: is_lit,
                                val_is_pure: is_pure,
                            };
                        } else if count < MAX_STORES {
                            pending[count] = PendingStore {
                                var,
                                stmt_node: at,
                                val_node: val,
                                val_is_literal: is_lit,
                                val_is_pure: is_pure,
                            };
                            count += 1;
                        }
                        at = next;
                        continue;
                    }
                }
                // Non-simple set! (e.g., `(set! (deref p) v)`): flush pending.
                count = 0;
                at = next;
                continue;
            }

            // Any other statement might read variables or call functions: forward literals if pure, then flush.
            count = 0;
            at = next;
        }
        Ok(())
    }

    pub(super) fn sroa_and_dse(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        provenance: &mut Provenance,
        parent: u32,
        first_stmt: u32,
        depth: u32,
    ) -> Result<(), Error> {
        if first_stmt == NO_NODE || depth > MAX_DEPTH || !self.can_fire() {
            return Ok(());
        }
        // Pass 1: Recurse into `let` / `begin` / `if` / `while` and run SROA on `let` forms.
        let mut at = first_stmt;
        while at != NO_NODE {
            let next = tree::next(system, nodes, at)?;
            let n = nodes.get(system, at)?;
            if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
                let h = tree::head(system, nodes, at)?;
                let hw = h.get();
                if hw == b"let" {
                    self.try_sroa_let(system, nodes, provenance, at)?;
                    let vec = tree::child(system, nodes, at, 1)?;
                    if vec != NO_NODE {
                        let body = tree::next(system, nodes, vec)?;
                        self.sroa_and_dse(system, nodes, provenance, at, body, depth + 1)?;
                    }
                } else if hw == b"begin" {
                    let body = tree::child(system, nodes, at, 1)?;
                    self.sroa_and_dse(system, nodes, provenance, at, body, depth + 1)?;
                } else if hw == b"if" {
                    let arm_t = tree::child(system, nodes, at, 2)?;
                    let arm_e = tree::child(system, nodes, at, 3)?;
                    if arm_t != NO_NODE {
                        self.sroa_and_dse(system, nodes, provenance, at, arm_t, depth + 1)?;
                    }
                    if arm_e != NO_NODE {
                        self.sroa_and_dse(system, nodes, provenance, at, arm_e, depth + 1)?;
                    }
                } else if hw == b"while" {
                    let body = tree::child(system, nodes, at, 2)?;
                    self.sroa_and_dse(system, nodes, provenance, at, body, depth + 1)?;
                }
            }
            at = next;
        }

        // Pass 2: Local straight-line store-to-load forwarding & dead non-volatile store elimination.
        let _ = parent;
        self.local_dse_block(system, nodes, provenance, first_stmt)
    }

    fn try_sroa_let(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        provenance: &mut Provenance,
        let_node: u32,
    ) -> Result<(), Error> {
        if !self.can_fire() {
            return Ok(());
        }
        let vec = tree::child(system, nodes, let_node, 1)?;
        if vec == NO_NODE || nodes.get(system, vec)?.bracket != Bracket::Square {
            return Ok(());
        }
        // Only handle single-binding `(let [^:mut s (make Record {:f1 v1 ...})] body...)` cleanly.
        let b = nodes.get(system, vec)?.first;
        if b == NO_NODE {
            return Ok(());
        }
        let val = tree::next(system, nodes, b)?;
        if val == NO_NODE || tree::next(system, nodes, val)? != NO_NODE {
            return Ok(());
        }
        let (name_node, is_mut) = cap_common::lisp::shape::binding_name(system, nodes, b)?;
        let agg = tree::text(system, nodes, name_node)?;
        if agg.length == 0 {
            return Ok(());
        }
        // Match `(make Record {:f1 v1, :f2 v2, ...})`.
        let vn = nodes.get(system, val)?;
        if vn.kind != Kind::List || vn.bracket != Bracket::Round {
            return Ok(());
        }
        if tree::head(system, nodes, val)?.get() != b"make" {
            return Ok(());
        }
        let map = tree::child(system, nodes, val, 2)?;
        if map == NO_NODE || nodes.get(system, map)?.bracket != Bracket::Curly {
            return Ok(());
        }
        let mut fields = [FieldSpec {
            field_name: Short::empty(),
            promoted: Short::empty(),
            init_node: NO_NODE,
        }; MAX_FIELDS];
        let mut fcount = 0usize;
        let mut stream = match FormStream::enter_map(system, nodes, map)? {
            Some(s) => s,
            None => return Ok(()),
        };
        while let Some((k, v)) = stream.next_pair(system, nodes)? {
            if fcount >= MAX_FIELDS {
                return Ok(());
            }
            if barriers::subtree_has_barrier(system, nodes, v, 0)? {
                return Ok(());
            }
            let kt = tree::text(system, nodes, k)?;
            let raw = kt.get();
            let fname_bytes = if !raw.is_empty() && raw[0] == b':' {
                &raw[1..]
            } else {
                raw
            };
            if fname_bytes.is_empty() {
                return Ok(());
            }
            let mut fshort = Short::empty();
            let fl = fname_bytes.len().min(64);
            fshort.bytes[..fl].copy_from_slice(&fname_bytes[..fl]);
            fshort.length = fl;
            let mut pbuf = [0u8; 64];
            let mut pl = 0;
            pl = append(&mut pbuf, pl, b"sroa.");
            pl = append(&mut pbuf, pl, agg.get());
            pl = append(&mut pbuf, pl, b".");
            pl = append(&mut pbuf, pl, fname_bytes);
            if pl >= 64 {
                return Ok(());
            }
            let mut pshort = Short::empty();
            pshort.bytes[..pl].copy_from_slice(&pbuf[..pl]);
            pshort.length = pl;
            fields[fcount] = FieldSpec {
                field_name: fshort,
                promoted: pshort,
                init_node: v,
            };
            fcount += 1;
        }
        if fcount == 0 {
            return Ok(());
        }

        // Verify `agg` never escapes in the `let` body: every use MUST be `(field agg <known_field>)`.
        let mut body = tree::next(system, nodes, vec)?;
        let mut saw_use = false;
        while body != NO_NODE {
            let mut ok = true;
            check_sroa_uses(
                system,
                nodes,
                body,
                agg.get(),
                &fields[..fcount],
                &mut saw_use,
                &mut ok,
                0,
            )?;
            if !ok {
                return Ok(());
            }
            body = tree::next(system, nodes, body)?;
        }
        if !saw_use {
            return Ok(());
        }

        // Rewrite `(let [^:mut s (make ...)] body...)` -> `(let [^:mut sroa.s.f1 v1, ...] body'...)`.
        // Each field value (including capability/pointer fields) stays a whole binding (`L009`).
        let orig_id = nodes.get(system, let_node)?.id;
        let new_vec = tree::list(system, nodes, NO_NODE, Bracket::Square)?;
        let mut i = 0;
        while i < fcount {
            let _ = if is_mut {
                mut_binding(system, nodes, new_vec, fields[i].promoted.get())?
            } else {
                tree::symbol(system, nodes, new_vec, fields[i].promoted.get())?
            };
            let _ = copy_within(system, nodes, fields[i].init_node, new_vec)?;
            i += 1;
        }
        tree::replace(system, nodes, vec, new_vec)?;

        let mut stmt = tree::next(system, nodes, new_vec)?;
        while stmt != NO_NODE {
            let next_s = tree::next(system, nodes, stmt)?;
            rewrite_sroa_fields(system, nodes, stmt, agg.get(), &fields[..fcount], 0)?;
            stmt = next_s;
        }
        provenance.link(
            system,
            nodes,
            let_node,
            rules::SROA_PROMOTE,
            orig_id,
            Role::Merged,
        )?;
        provenance.fired(system, nodes, let_node, rules::SROA_PROMOTE)?;
        self.fired += 1;
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
fn check_sroa_uses(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    agg: &[u8],
    fields: &[FieldSpec],
    saw_use: &mut bool,
    ok: &mut bool,
    depth: u32,
) -> Result<(), Error> {
    if !*ok || node == NO_NODE || depth > MAX_DEPTH {
        if depth > MAX_DEPTH {
            *ok = false;
        }
        return Ok(());
    }
    let n = nodes.get(system, node)?;
    if n.kind == Kind::Symbol {
        let t = tree::text(system, nodes, node)?;
        if t.get() == agg {
            // Bare occurrence of `agg` outside `(field agg f)` -> escapes!
            *ok = false;
        }
        return Ok(());
    }
    if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
        let h = tree::head(system, nodes, node)?;
        let hw = h.get();
        if barriers::is_effect_barrier(hw) || one_of(hw, &SKIP) {
            if expr_mentions_symbol(system, nodes, node, agg, 0)? {
                *ok = false;
            }
            return Ok(());
        }
        if hw == b"field" {
            let recv = tree::child(system, nodes, node, 1)?;
            let fld = tree::child(system, nodes, node, 2)?;
            if recv != NO_NODE
                && fld != NO_NODE
                && nodes.get(system, recv)?.kind == Kind::Symbol
                && tree::text(system, nodes, recv)?.get() == agg
            {
                let ft = tree::text(system, nodes, fld)?;
                let mut known = false;
                let mut i = 0;
                while i < fields.len() {
                    if fields[i].field_name.get() == ft.get() {
                        known = true;
                        break;
                    }
                    i += 1;
                }
                if known {
                    *saw_use = true;
                    return Ok(());
                }
                *ok = false;
                return Ok(());
            }
        }
        if hw == b"addr-of" || hw == b"borrow" || hw == b"borrow-mut" {
            if expr_mentions_symbol(system, nodes, node, agg, 0)? {
                *ok = false;
                return Ok(());
            }
        }
    }
    let mut at = n.first;
    while at != NO_NODE && *ok {
        check_sroa_uses(system, nodes, at, agg, fields, saw_use, ok, depth + 1)?;
        at = nodes.get(system, at)?.next;
    }
    Ok(())
}

fn collect_addressed(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    out: &mut [Short; 32],
    count: &mut usize,
    depth: u32,
) -> Result<(), Error> {
    if node == NO_NODE || depth > MAX_DEPTH {
        return Ok(());
    }
    let n = nodes.get(system, node)?;
    if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
        let h = tree::head(system, nodes, node)?;
        let hw = h.get();
        if hw == b"addr-of" || hw == b"borrow" || hw == b"borrow-mut" {
            let a = tree::child(system, nodes, node, 1)?;
            if a != NO_NODE && nodes.get(system, a)?.kind == Kind::Symbol {
                let t = tree::text(system, nodes, a)?;
                if t.length > 0 && !in_list(&out[..*count], t.get()) && *count < 32 {
                    out[*count] = t;
                    *count += 1;
                }
            }
        }
    }
    let mut at = n.first;
    while at != NO_NODE {
        collect_addressed(system, nodes, at, out, count, depth + 1)?;
        at = nodes.get(system, at)?.next;
    }
    Ok(())
}

fn copy_within(
    system: &mut System,
    nodes: &mut Nodes,
    src: u32,
    parent: u32,
) -> Result<u32, Error> {
    let n = nodes.get(system, src)?;
    if n.kind == Kind::List {
        let list = tree::list(system, nodes, parent, n.bracket)?;
        let mut at = n.first;
        while at != NO_NODE {
            let next_c = nodes.get(system, at)?.next;
            let _ = copy_within(system, nodes, at, list)?;
            at = next_c;
        }
        Ok(list)
    } else {
        tree::copy_atom(system, nodes, src, parent)
    }
}

fn expr_mentions_symbol(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    sym: &[u8],
    depth: u32,
) -> Result<bool, Error> {
    if node == NO_NODE || depth > MAX_DEPTH {
        return Ok(false);
    }
    let n = nodes.get(system, node)?;
    if n.kind == Kind::Symbol {
        return Ok(tree::text(system, nodes, node)?.get() == sym);
    }
    let mut at = n.first;
    while at != NO_NODE {
        if expr_mentions_symbol(system, nodes, at, sym, depth + 1)? {
            return Ok(true);
        }
        at = nodes.get(system, at)?.next;
    }
    Ok(false)
}

fn find_pending(pending: &[PendingStore], var: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < pending.len() {
        if pending[i].var.get() == var {
            return Some(i);
        }
        i += 1;
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn forward_literals_in_expr(
    system: &mut System,
    nodes: &mut Nodes,
    provenance: &mut Provenance,
    node: u32,
    pending: &[PendingStore],
    fired: &mut u64,
    bisect_limit: Option<u64>,
    depth: u32,
) -> Result<(), Error> {
    if node == NO_NODE || depth > MAX_DEPTH {
        return Ok(());
    }
    if let Some(lim) = bisect_limit
        && *fired >= lim
    {
        return Ok(());
    }
    let n = nodes.get(system, node)?;
    if n.kind == Kind::Symbol {
        let t = tree::text(system, nodes, node)?;
        if let Some(idx) = find_pending(pending, t.get())
            && pending[idx].val_is_literal
        {
            let orig_id = n.id;
            let lit = tree::copy_atom(system, nodes, pending[idx].val_node, NO_NODE)?;
            tree::replace(system, nodes, node, lit)?;
            provenance.made(system, nodes, lit, rules::DSE_FORWARD, orig_id)?;
            provenance.fired(system, nodes, lit, rules::DSE_FORWARD)?;
            *fired += 1;
        }
        return Ok(());
    }
    if n.kind != Kind::List || n.bracket != Bracket::Round || n.first == NO_NODE {
        return Ok(());
    }
    let h = tree::head(system, nodes, node)?;
    let hw = h.get();
    if barriers::is_effect_barrier(hw) || one_of(hw, &SKIP) || hw == b"set!" || hw == b"field" {
        return Ok(());
    }
    let mut at = nodes.get(system, n.first)?.next;
    while at != NO_NODE {
        let next = nodes.get(system, at)?.next;
        forward_literals_in_expr(
            system,
            nodes,
            provenance,
            at,
            pending,
            fired,
            bisect_limit,
            depth + 1,
        )?;
        at = next;
    }
    Ok(())
}

fn in_list(list: &[Short], name: &[u8]) -> bool {
    let mut i = 0;
    while i < list.len() {
        if list[i].get() == name {
            return true;
        }
        i += 1;
    }
    false
}

fn is_atom_literal(system: &mut System, nodes: &mut Nodes, node: u32) -> Result<bool, Error> {
    if node == NO_NODE {
        return Ok(false);
    }
    let n = nodes.get(system, node)?;
    Ok(n.kind == Kind::Integer || n.kind == Kind::Boolean)
}

fn is_pure_rhs(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    depth: u32,
) -> Result<bool, Error> {
    if node == NO_NODE || depth > 16 {
        return Ok(false);
    }
    let n = nodes.get(system, node)?;
    if n.kind == Kind::Integer || n.kind == Kind::Boolean || n.kind == Kind::Symbol {
        return Ok(true);
    }
    if n.kind != Kind::List || n.bracket != Bracket::Round || n.first == NO_NODE {
        return Ok(false);
    }
    let h = tree::head(system, nodes, node)?;
    let hw = h.get();
    if !one_of(
        hw,
        &[
            b"the",
            b"add.wrap",
            b"sub.wrap",
            b"mul.wrap",
            b"and",
            b"or",
            b"xor",
            b"not",
            b"shl.mask",
            b"shr.mask",
            b"sar.mask",
            b"cast",
            b"cast.bits",
        ],
    ) {
        return Ok(false);
    }
    let mut at = nodes.get(system, n.first)?.next;
    if hw == b"the" || hw == b"cast" || hw == b"cast.bits" {
        if at == NO_NODE {
            return Ok(false);
        }
        let ty = at;
        if nodes.get(system, ty)?.kind == Kind::Symbol
            && !fold::is_scalar_type(tree::text(system, nodes, ty)?.get())
        {
            return Ok(false);
        }
        at = nodes.get(system, at)?.next;
    }
    while at != NO_NODE {
        if !is_pure_rhs(system, nodes, at, depth + 1)? {
            return Ok(false);
        }
        at = nodes.get(system, at)?.next;
    }
    Ok(true)
}

fn mut_binding(
    system: &mut System,
    nodes: &mut Nodes,
    parent: u32,
    name: &[u8],
) -> Result<u32, Error> {
    let wrap = tree::list(system, nodes, parent, Bracket::Round)?;
    let mut wn = nodes.get(system, wrap)?;
    wn.quote = Quote::Meta;
    nodes.set(system, wrap, &wn)?;
    let _ = tree::symbol(system, nodes, wrap, b"meta")?;
    let _ = tree::symbol(system, nodes, wrap, b":mut")?;
    let _ = tree::symbol(system, nodes, wrap, name)?;
    Ok(wrap)
}

fn rewrite_sroa_fields(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    agg: &[u8],
    fields: &[FieldSpec],
    depth: u32,
) -> Result<(), Error> {
    if node == NO_NODE || depth > MAX_DEPTH {
        return Ok(());
    }
    let n = nodes.get(system, node)?;
    if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
        if tree::head(system, nodes, node)?.get() == b"field" {
            let recv = tree::child(system, nodes, node, 1)?;
            let fld = tree::child(system, nodes, node, 2)?;
            if recv != NO_NODE
                && fld != NO_NODE
                && nodes.get(system, recv)?.kind == Kind::Symbol
                && tree::text(system, nodes, recv)?.get() == agg
            {
                let ft = tree::text(system, nodes, fld)?;
                let mut i = 0;
                while i < fields.len() {
                    if fields[i].field_name.get() == ft.get() {
                        let sym = tree::symbol(system, nodes, NO_NODE, fields[i].promoted.get())?;
                        tree::replace(system, nodes, node, sym)?;
                        return Ok(());
                    }
                    i += 1;
                }
            }
        }
    }
    let mut at = n.first;
    while at != NO_NODE {
        let next = nodes.get(system, at)?.next;
        rewrite_sroa_fields(system, nodes, at, agg, fields, depth + 1)?;
        at = next;
    }
    Ok(())
}
