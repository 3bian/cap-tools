// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Trap-safe Loop-Invariant Code Motion (`rules::LICM_HOIST`, `SEM-001`,
//! `OPTC-012`) and capability-aware Loop Strength Reduction
//! (`rules::LSR_REDUCE`, `yadd`/`yaddi`/`cincaddr`, `CAP-004`, `OPTC-005`).

use cap_common::facts::role::Role;
use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::quote::Quote;
use cap_common::system::system::System;
use cap_common::text::words::{append, one_of};

use crate::barriers;
use crate::rules;
use crate::scev::{AddRec, copy_within, literal_int};
use crate::trace::Provenance;
use crate::tree::{self, Short};

const LICM_PURE_OPS: [&[u8]; 13] = [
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
    b"yadd",
    b"yaddi",
    b"cincaddr",
];

const MAX_DEPTH: u32 = 96;

const MAX_NAMES: usize = 64;

struct LoopNames {
    items: [Short; MAX_NAMES],
    count: usize,
    overflow: bool,
}

#[derive(Clone, Copy)]
struct LsrCandidate {
    expr_node: u32,
    kind: LsrKind,
    stride: i64,
}

#[derive(Clone, Copy)]
enum LsrKind {
    CapYadd(u32),
    CapCincaddr(u32),
    ScalarMul,
}

impl LoopNames {
    fn contains(&self, name: &[u8]) -> bool {
        if self.overflow {
            return true;
        }
        let mut i = 0;
        while i < self.count {
            if self.items[i].get() == name {
                return true;
            }
            i += 1;
        }
        false
    }

    fn new() -> LoopNames {
        LoopNames {
            items: [Short::empty(); MAX_NAMES],
            count: 0,
            overflow: false,
        }
    }

    fn note(&mut self, name: Short) {
        if name.length == 0 || self.overflow {
            return;
        }
        let mut i = 0;
        while i < self.count {
            if self.items[i].get() == name.get() {
                return;
            }
            i += 1;
        }
        if self.count < MAX_NAMES {
            self.items[self.count] = name;
            self.count += 1;
        } else {
            self.overflow = true;
        }
    }
}

fn collect_loop_variants(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    names: &mut LoopNames,
    depth: u32,
) -> Result<(), Error> {
    if node == NO_NODE || depth > MAX_DEPTH {
        return Ok(());
    }
    let n = nodes.get(system, node)?;
    if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
        let h = tree::head(system, nodes, node)?;
        let hw = h.get();
        if hw == b"set!" || hw == b"addr-of" || hw == b"borrow-mut" {
            let target = tree::child(system, nodes, node, 1)?;
            if target != NO_NODE && nodes.get(system, target)?.kind == Kind::Symbol {
                let t = tree::text(system, nodes, target)?;
                names.note(t);
            }
        } else if hw == b"let" {
            let vec = tree::child(system, nodes, node, 1)?;
            if vec != NO_NODE && nodes.get(system, vec)?.bracket == Bracket::Square {
                let mut b = nodes.get(system, vec)?.first;
                while b != NO_NODE {
                    let val = tree::next(system, nodes, b)?;
                    if val == NO_NODE {
                        break;
                    }
                    let (name_node, _) = cap_common::lisp::shape::binding_name(system, nodes, b)?;
                    let t = tree::text(system, nodes, name_node)?;
                    names.note(t);
                    b = tree::next(system, nodes, val)?;
                }
            }
        }
    }
    let mut at = n.first;
    while at != NO_NODE {
        collect_loop_variants(system, nodes, at, names, depth + 1)?;
        at = nodes.get(system, at)?.next;
    }
    Ok(())
}

fn contains_continue(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    depth: u32,
) -> Result<bool, Error> {
    if node == NO_NODE || depth > MAX_DEPTH {
        return Ok(true);
    }
    let n = nodes.get(system, node)?;
    if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
        let h = tree::head(system, nodes, node)?;
        if h.get() == b"continue" {
            return Ok(true);
        }
    }
    let mut at = n.first;
    while at != NO_NODE {
        if contains_continue(system, nodes, at, depth + 1)? {
            return Ok(true);
        }
        at = nodes.get(system, at)?.next;
    }
    Ok(false)
}

fn find_licm_candidate(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    variants: &LoopNames,
    depth: u32,
) -> Result<Option<u32>, Error> {
    if node == NO_NODE || depth > MAX_DEPTH {
        return Ok(None);
    }
    let n = nodes.get(system, node)?;
    if n.kind != Kind::List || n.bracket != Bracket::Round || n.first == NO_NODE {
        return Ok(None);
    }
    let h = tree::head(system, nodes, node)?;
    let hw = h.get();
    if barriers::is_effect_barrier(hw) || hw == b"while" || hw == b"loop" {
        return Ok(None);
    }
    // Check if this whole expression is pure, trap-free, and loop-invariant.
    let mut has_sym = false;
    if is_licm_pure(system, nodes, node, variants, &mut has_sym, 0)? && has_sym {
        return Ok(Some(node));
    }
    // Otherwise descend into operands (skipping set! target and let binding names).
    let mut at = nodes.get(system, n.first)?.next;
    if hw == b"set!" {
        if at == NO_NODE {
            return Ok(None);
        }
        at = nodes.get(system, at)?.next;
    } else if hw == b"let" {
        if at == NO_NODE {
            return Ok(None);
        }
        // Check let initializer values too.
        if nodes.get(system, at)?.bracket == Bracket::Square {
            let mut b = nodes.get(system, at)?.first;
            while b != NO_NODE {
                let val = tree::next(system, nodes, b)?;
                if val == NO_NODE {
                    break;
                }
                if let Some(c) = find_licm_candidate(system, nodes, val, variants, depth + 1)? {
                    return Ok(Some(c));
                }
                b = tree::next(system, nodes, val)?;
            }
        }
        at = nodes.get(system, at)?.next;
    }
    while at != NO_NODE {
        if let Some(c) = find_licm_candidate(system, nodes, at, variants, depth + 1)? {
            return Ok(Some(c));
        }
        at = nodes.get(system, at)?.next;
    }
    Ok(None)
}

fn find_lsr_candidate(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    iv: &[u8],
    variants: &LoopNames,
    depth: u32,
) -> Result<Option<LsrCandidate>, Error> {
    if node == NO_NODE || depth > MAX_DEPTH {
        return Ok(None);
    }
    let n = nodes.get(system, node)?;
    if n.kind != Kind::List || n.bracket != Bracket::Round || n.first == NO_NODE {
        return Ok(None);
    }
    let h = tree::head(system, nodes, node)?;
    let hw = h.get();
    if barriers::is_effect_barrier(hw) || hw == b"while" || hw == b"loop" {
        return Ok(None);
    }
    if hw == b"yadd" || hw == b"cincaddr" {
        let base = tree::child(system, nodes, node, 1)?;
        let off = tree::child(system, nodes, node, 2)?;
        if base != NO_NODE
            && off != NO_NODE
            && nodes.get(system, base)?.kind == Kind::Symbol
        {
            let bt = tree::text(system, nodes, base)?;
            if bt.length > 0
                && !variants.contains(bt.get())
                && bt.get() != iv
                && let Some(stride) = match_iv_mul(system, nodes, off, iv)?
                && stride != 0
            {
                let kind = if hw == b"yadd" {
                    LsrKind::CapYadd(base)
                } else {
                    LsrKind::CapCincaddr(base)
                };
                return Ok(Some(LsrCandidate {
                    expr_node: node,
                    kind,
                    stride,
                }));
            }
        }
    }
    if hw == b"mul.wrap"
        && let Some(stride) = match_iv_mul(system, nodes, node, iv)?
        && (stride > 1 || stride < -1)
    {
        return Ok(Some(LsrCandidate {
            expr_node: node,
            kind: LsrKind::ScalarMul,
            stride,
        }));
    }
    let mut at = nodes.get(system, n.first)?.next;
    while at != NO_NODE {
        if let Some(c) = find_lsr_candidate(system, nodes, at, iv, variants, depth + 1)? {
            return Ok(Some(c));
        }
        at = nodes.get(system, at)?.next;
    }
    Ok(None)
}

fn fresh_name(prefix: &[u8], counter: u64) -> Short {
    let mut buf = [0u8; 64];
    let mut n = append(&mut buf, 0, prefix);
    let mut digits = [0u8; 20];
    let mut d = 0;
    let mut v = counter;
    if v == 0 {
        digits[0] = b'0';
        d = 1;
    } else {
        while v > 0 {
            digits[d] = b'0' + (v % 10) as u8;
            v /= 10;
            d += 1;
        }
    }
    while d > 0 {
        d -= 1;
        if n < 64 {
            buf[n] = digits[d];
            n += 1;
        }
    }
    let mut s = Short::empty();
    s.bytes[..n].copy_from_slice(&buf[..n]);
    s.length = n;
    s
}

fn is_licm_pure(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    variants: &LoopNames,
    has_sym: &mut bool,
    depth: u32,
) -> Result<bool, Error> {
    if node == NO_NODE || depth > 16 {
        return Ok(false);
    }
    let n = nodes.get(system, node)?;
    if n.kind != Kind::List || n.bracket != Bracket::Round || n.first == NO_NODE {
        return Ok(false);
    }
    let h = tree::head(system, nodes, node)?;
    let hw = h.get();
    // Strictly refuse `.trap`, divisions, memory loads/stores, calls, and barriers (`SEM-001`).
    if !one_of(hw, &LICM_PURE_OPS) {
        return Ok(false);
    }
    let mut at = nodes.get(system, n.first)?.next;
    while at != NO_NODE {
        let cn = nodes.get(system, at)?;
        match cn.kind {
            Kind::Integer | Kind::Boolean => {}
            Kind::Symbol => {
                let t = tree::text(system, nodes, at)?;
                if t.length == 0 || variants.contains(t.get()) {
                    return Ok(false);
                }
                *has_sym = true;
            }
            Kind::List => {
                if !is_licm_pure(system, nodes, at, variants, has_sym, depth + 1)? {
                    return Ok(false);
                }
            }
            _ => return Ok(false),
        }
        at = cn.next;
    }
    Ok(true)
}

fn is_step_stmt_for(
    system: &mut System,
    nodes: &mut Nodes,
    stmt: u32,
    var: &[u8],
) -> Result<bool, Error> {
    if stmt == NO_NODE || tree::head(system, nodes, stmt)?.get() != b"set!" {
        return Ok(false);
    }
    let target = tree::child(system, nodes, stmt, 1)?;
    Ok(tree::text(system, nodes, target)?.get() == var)
}

fn match_iv_mul(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    iv: &[u8],
) -> Result<Option<i64>, Error> {
    if node == NO_NODE {
        return Ok(None);
    }
    let n = nodes.get(system, node)?;
    if n.kind != Kind::List || n.bracket != Bracket::Round || n.children != 3 {
        return Ok(None);
    }
    if tree::head(system, nodes, node)?.get() != b"mul.wrap" {
        return Ok(None);
    }
    let a = tree::child(system, nodes, node, 1)?;
    let b = tree::child(system, nodes, node, 2)?;
    if tree::text(system, nodes, a)?.get() == iv
        && let Some(k) = literal_int(system, nodes, b)?
    {
        return Ok(Some(k));
    }
    if tree::text(system, nodes, b)?.get() == iv
        && let Some(k) = literal_int(system, nodes, a)?
    {
        return Ok(Some(k));
    }
    Ok(None)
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

/// Hoist a single trap-free loop-invariant expression out of a `(while ...)` node
/// into a preheader `(let [licm.N EXPR] (while ...))`, refusing barriers and `.trap` ops.
pub(super) fn try_licm_while(
    system: &mut System,
    nodes: &mut Nodes,
    provenance: &mut Provenance,
    while_node: u32,
    fired: &mut u64,
    bisect_limit: Option<u64>,
) -> Result<bool, Error> {
    if let Some(lim) = bisect_limit
        && *fired >= lim
    {
        return Ok(false);
    }
    if while_node == NO_NODE || tree::head(system, nodes, while_node)?.get() != b"while" {
        return Ok(false);
    }
    if barriers::subtree_has_loop_barrier(system, nodes, while_node, 0)? {
        return Ok(false);
    }
    let mut variants = LoopNames::new();
    collect_loop_variants(system, nodes, while_node, &mut variants, 0)?;

    let first_body = tree::child(system, nodes, while_node, 2)?;
    let mut stmt = first_body;
    let mut cand: Option<u32> = None;
    while stmt != NO_NODE {
        if let Some(c) = find_licm_candidate(system, nodes, stmt, &variants, 0)? {
            cand = Some(c);
            break;
        }
        stmt = tree::next(system, nodes, stmt)?;
    }
    let expr = match cand {
        Some(e) => e,
        None => return Ok(false),
    };

    let name = fresh_name(b"licm.", *fired);
    if tree::mentions(system, nodes, while_node, name.get())? {
        return Ok(false);
    }
    let expr_id = nodes.get(system, expr)?.id;
    let while_id = nodes.get(system, while_node)?.id;

    let let_node = tree::list(system, nodes, NO_NODE, Bracket::Round)?;
    let _ = tree::symbol(system, nodes, let_node, b"let")?;
    let vec = tree::list(system, nodes, let_node, Bracket::Square)?;
    let _ = tree::symbol(system, nodes, vec, name.get())?;
    let hoisted = copy_within(system, nodes, expr, vec)?;

    let sym = tree::symbol(system, nodes, NO_NODE, name.get())?;
    tree::replace(system, nodes, expr, sym)?;

    tree::replace(system, nodes, while_node, let_node)?;
    tree::append(system, nodes, let_node, while_node)?;

    provenance.made(system, nodes, let_node, rules::LICM_HOIST, while_id)?;
    provenance.link(
        system,
        nodes,
        hoisted,
        rules::LICM_HOIST,
        expr_id,
        Role::Merged,
    )?;
    provenance.link(
        system,
        nodes,
        sym,
        rules::LICM_HOIST,
        expr_id,
        Role::Contributing,
    )?;
    provenance.fired(system, nodes, let_node, rules::LICM_HOIST)?;
    *fired += 1;
    Ok(true)
}

/// Perform capability-aware Loop Strength Reduction on a counted `(let [...] (while ...))` loop.
pub(super) fn try_lsr_counted_loop(
    system: &mut System,
    nodes: &mut Nodes,
    provenance: &mut Provenance,
    let_node: u32,
    while_node: u32,
    rec: &AddRec,
    fired: &mut u64,
    bisect_limit: Option<u64>,
) -> Result<bool, Error> {
    if let Some(lim) = bisect_limit
        && *fired >= lim
    {
        return Ok(false);
    }
    if barriers::subtree_has_loop_barrier(system, nodes, while_node, 0)? {
        return Ok(false);
    }
    if contains_continue(system, nodes, while_node, 0)? {
        return Ok(false);
    }
    let vec = tree::child(system, nodes, let_node, 1)?;
    if vec == NO_NODE || nodes.get(system, vec)?.bracket != Bracket::Square {
        return Ok(false);
    }
    let first_body = tree::child(system, nodes, while_node, 2)?;
    if first_body == NO_NODE {
        return Ok(false);
    }
    // Verify the final top-level statement in `while_node` is the induction step on `rec.var`.
    let mut last_stmt = first_body;
    while tree::next(system, nodes, last_stmt)? != NO_NODE {
        last_stmt = tree::next(system, nodes, last_stmt)?;
    }
    if !is_step_stmt_for(system, nodes, last_stmt, rec.var.get())? {
        return Ok(false);
    }

    let mut variants = LoopNames::new();
    collect_loop_variants(system, nodes, while_node, &mut variants, 0)?;

    // Scan body statements strictly BEFORE `last_stmt` for LSR candidates.
    let mut stmt = first_body;
    let mut found: Option<LsrCandidate> = None;
    while stmt != NO_NODE && stmt != last_stmt {
        if let Some(c) = find_lsr_candidate(system, nodes, stmt, rec.var.get(), &variants, 0)? {
            found = Some(c);
            break;
        }
        stmt = tree::next(system, nodes, stmt)?;
    }
    let cand = match found {
        Some(c) => c,
        None => return Ok(false),
    };
    let delta = match rec.step.checked_mul(cand.stride) {
        Some(d) => d,
        None => return Ok(false),
    };
    let init_off = match rec.start.checked_mul(cand.stride) {
        Some(o) => o,
        None => return Ok(false),
    };
    if let LsrKind::CapYadd(_) = cand.kind {
        // Keep yaddi immediate within RISC-V 12-bit signed range.
        if !(-2048..=2047).contains(&delta) || !(-2048..=2047).contains(&init_off) {
            return Ok(false);
        }
    }

    let name = fresh_name(b"lsr.", *fired);
    if tree::mentions(system, nodes, let_node, name.get())? {
        return Ok(false);
    }
    let orig_id = nodes.get(system, cand.expr_node)?.id;

    // 1. Append `^:mut lsr.N <init>` to the enclosing `let` vector.
    let _ = mut_binding(system, nodes, vec, name.get())?;
    match cand.kind {
        LsrKind::CapYadd(base) => {
            if init_off == 0 {
                let _ = copy_within(system, nodes, base, vec)?;
            } else {
                let init_expr = tree::list(system, nodes, vec, Bracket::Round)?;
                let _ = tree::symbol(system, nodes, init_expr, b"yaddi")?;
                let _ = copy_within(system, nodes, base, init_expr)?;
                let _ = tree::integer(system, nodes, init_expr, init_off as i128)?;
            }
        }
        LsrKind::CapCincaddr(base) => {
            if init_off == 0 {
                let _ = copy_within(system, nodes, base, vec)?;
            } else {
                let init_expr = tree::list(system, nodes, vec, Bracket::Round)?;
                let _ = tree::symbol(system, nodes, init_expr, b"cincaddr")?;
                let _ = copy_within(system, nodes, base, init_expr)?;
                let _ = tree::integer(system, nodes, init_expr, init_off as i128)?;
            }
        }
        LsrKind::ScalarMul => {
            let _ = tree::integer(system, nodes, vec, init_off as i128)?;
        }
    }

    // 2. Replace the matched loop-body expression with `lsr.N`.
    let sym = tree::symbol(system, nodes, NO_NODE, name.get())?;
    tree::replace(system, nodes, cand.expr_node, sym)?;

    // 3. Append `(set! lsr.N (<op> lsr.N delta))` right after `last_stmt` in `while_node`.
    let step_stmt = tree::list(system, nodes, while_node, Bracket::Round)?;
    let _ = tree::symbol(system, nodes, step_stmt, b"set!")?;
    let _ = tree::symbol(system, nodes, step_stmt, name.get())?;
    let step_rhs = tree::list(system, nodes, step_stmt, Bracket::Round)?;
    let step_op: &[u8] = match cand.kind {
        LsrKind::CapYadd(_) => b"yaddi",
        LsrKind::CapCincaddr(_) => b"cincaddr",
        LsrKind::ScalarMul => b"add.wrap",
    };
    let _ = tree::symbol(system, nodes, step_rhs, step_op)?;
    let _ = tree::symbol(system, nodes, step_rhs, name.get())?;
    let _ = tree::integer(system, nodes, step_rhs, delta as i128)?;

    provenance.link(
        system,
        nodes,
        sym,
        rules::LSR_REDUCE,
        orig_id,
        Role::Merged,
    )?;
    provenance.made(system, nodes, step_stmt, rules::LSR_REDUCE, orig_id)?;
    provenance.fired(system, nodes, sym, rules::LSR_REDUCE)?;
    *fired += 1;
    Ok(true)
}
