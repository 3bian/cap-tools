// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Effect, region, lease, volatile/MMIO/DMA, capability-provenance, and
//! compartment-boundary barrier predicates (`OPTC-005`, `OPTC-012`, `OPTC-TST-004`).

use cap_common::lisp::error::Error;
use cap_common::lisp::form_stream::FormStream;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::text::words::one_of;

use crate::tree::{self, Short};

const ASM_BARRIERS: [&[u8]; 9] = [
    b"fence",
    b"fence.i",
    b"fence.tso",
    b"ecall",
    b"ebreak",
    b"wfi",
    b"mret",
    b"sret",
    b"csrrw",
];

const REGION_BARRIERS: [&[u8]; 6] = [
    b"with-region",
    b"region-enter",
    b"region-exit",
    b"end-lease",
    b"drop",
    b"release-lease",
];

const VOLATILE_AND_FENCE: [&[u8]; 20] = [
    b"volatile-load",
    b"volatile-store",
    b"volatile-read",
    b"volatile-write",
    b"volatile-zero",
    b"explicit-bzero",
    b"explicit_bzero",
    b"secure-zero",
    b"memset-explicit",
    b"memset_explicit",
    b"fence",
    b"fence.i",
    b"fence.tso",
    b"dma-fence",
    b"memory-barrier",
    b"atomic-load",
    b"atomic-store",
    b"atomic-rmw",
    b"mmio-read",
    b"mmio-write",
];

/// Extract `:compartment` symbol/string from a map attribute node (if present).
pub fn attr_compartment(
    system: &mut System,
    nodes: &mut Nodes,
    map: u32,
) -> Result<Option<Short>, Error> {
    let mut stream = match FormStream::enter_map(system, nodes, map)? {
        Some(s) => s,
        None => return Ok(None),
    };
    while let Some((k, v)) = stream.next_pair(system, nodes)? {
        let kt = tree::text(system, nodes, k)?;
        if kt.get() == b":compartment" || kt.get() == b":cheri-compartment" {
            let vt = tree::text(system, nodes, v)?;
            if vt.length > 0 {
                return Ok(Some(vt));
            }
        }
    }
    Ok(None)
}

pub fn is_asm_barrier(op: &[u8]) -> bool {
    if one_of(op, &ASM_BARRIERS) {
        return true;
    }
    op.starts_with(b"amo")
        || op.starts_with(b"lr.")
        || op.starts_with(b"sc.")
        || op.starts_with(b"csr")
}

/// Returns true if an assembly mnemonic manipulates capabilities (`OPTC-005`).
pub fn is_capability_op(op: &[u8]) -> bool {
    op.starts_with(b"y")
        || op.starts_with(b"c.ly")
        || op.starts_with(b"c.sy")
        || op.starts_with(b"c.cl")
        || op.starts_with(b"c.cs")
        || op.starts_with(b"c.cinc")
        || op.starts_with(b"c.cjal")
        || op.starts_with(b"c.cjr")
        || op.starts_with(b"cinc")
        || op.starts_with(b"cset")
        || op.starts_with(b"cget")
        || op.starts_with(b"cseal")
        || op.starts_with(b"cunseal")
        || op.starts_with(b"cmove")
        || op.starts_with(b"cspecial")
        || op == b"lc"
        || op == b"sc"
        || op == b"ly"
        || op == b"sy"
        || op == b"auipcc"
        || op == b"auicgp"
        || op == b"cjal"
        || op == b"cjalr"
}

/// Returns true if an attribute map marks a constant-time function (`:constant-time true`, `OPT-009`).
pub fn is_constant_time_attr(
    system: &mut System,
    nodes: &mut Nodes,
    map: u32,
) -> Result<bool, Error> {
    let mut stream = match FormStream::enter_map(system, nodes, map)? {
        Some(s) => s,
        None => return Ok(false),
    };
    while let Some((k, v)) = stream.next_pair(system, nodes)? {
        let kt = tree::text(system, nodes, k)?;
        if kt.get() == b":constant-time" || kt.get() == b":secret" {
            let vn = nodes.get(system, v)?;
            if vn.kind == Kind::Boolean {
                if vn.value != 0 {
                    return Ok(true);
                }
            } else {
                let vt = tree::text(system, nodes, v)?;
                if vt.get() != b"false" {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

pub fn is_effect_barrier(head: &[u8]) -> bool {
    is_loop_barrier(head) || head == b"trap"
}

/// Returns true if an attribute map marks an exported entry point (`:export` / `:compartment-export`).
pub fn is_export_attr(system: &mut System, nodes: &mut Nodes, map: u32) -> Result<bool, Error> {
    let mut stream = match FormStream::enter_map(system, nodes, map)? {
        Some(s) => s,
        None => return Ok(false),
    };
    while let Some((k, v)) = stream.next_pair(system, nodes)? {
        let kt = tree::text(system, nodes, k)?;
        if kt.get() == b":export" || kt.get() == b":compartment-export" {
            let vt = tree::text(system, nodes, v)?;
            if vt.get() != b"false" {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub fn is_loop_barrier(head: &[u8]) -> bool {
    is_region_barrier(head)
        || is_volatile_or_fence(head)
        || head == b"asm"
        || head == b"unsafe"
        || head == b"longjmp"
        || head == b"c/longjmp"
}

/// Returns true if an attribute map forbids source-level `cap-opt` inlining
/// (`:inline :never`, `:inline :always` which is lowered by `cap-lisp`, `:noinline`,
/// `:no-inline`, `:section`, `:naked`, `:interrupt`, `:entry`, or sealed compartment).
pub fn is_no_inline_attr(system: &mut System, nodes: &mut Nodes, map: u32) -> Result<bool, Error> {
    let mut stream = match FormStream::enter_map(system, nodes, map)? {
        Some(s) => s,
        None => return Ok(false),
    };
    while let Some((k, v)) = stream.next_pair(system, nodes)? {
        let kt = tree::text(system, nodes, k)?;
        let kw = kt.get();
        if kw == b":inline" {
            let vt = tree::text(system, nodes, v)?;
            let vw = vt.get();
            if vw == b":never" || vw == b"never" || vw == b":always" || vw == b"always" {
                return Ok(true);
            }
        } else if kw == b":section" {
            return Ok(true);
        } else if kw == b":noinline"
            || kw == b":no-inline"
            || kw == b":naked"
            || kw == b":interrupt"
            || kw == b":entry"
            || kw == b":sealed"
            || kw == b":compartment-call"
        {
            let vt = tree::text(system, nodes, v)?;
            if vt.get() != b"false" {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub fn is_region_barrier(head: &[u8]) -> bool {
    one_of(head, &REGION_BARRIERS)
}

/// Returns true if an attribute map marks a sealed / cross-compartment boundary.
pub fn is_sealed_attr(system: &mut System, nodes: &mut Nodes, map: u32) -> Result<bool, Error> {
    let mut stream = match FormStream::enter_map(system, nodes, map)? {
        Some(s) => s,
        None => return Ok(false),
    };
    while let Some((k, v)) = stream.next_pair(system, nodes)? {
        let kt = tree::text(system, nodes, k)?;
        if kt.get() == b":sealed" || kt.get() == b":compartment-call" || kt.get() == b":no-inline"
        {
            let vt = tree::text(system, nodes, v)?;
            if vt.get() == b"true" {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub fn is_volatile_or_fence(head: &[u8]) -> bool {
    if one_of(head, &VOLATILE_AND_FENCE) {
        return true;
    }
    head.starts_with(b"volatile-")
        || head.starts_with(b"mmio-")
        || head.starts_with(b"atomic-")
        || head.starts_with(b"dma-")
}

/// Returns true if two optional compartment tags belong to the same isolation domain.
pub fn same_compartment(a: Option<Short>, b: Option<Short>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => x.get() == y.get(),
        _ => false,
    }
}

/// Recursively checks whether a source LISP subtree contains any region, lease,
/// volatile/MMIO/scrub, DMA fence, or inline-asm barrier.
pub fn subtree_has_barrier(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    depth: u32,
) -> Result<bool, Error> {
    if node == NO_NODE || depth > 128 {
        return Ok(true);
    }
    let n = nodes.get(system, node)?;
    if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
        let h = tree::head(system, nodes, node)?;
        if is_effect_barrier(h.get()) {
            return Ok(true);
        }
    }
    let mut at = n.first;
    while at != NO_NODE {
        if subtree_has_barrier(system, nodes, at, depth + 1)? {
            return Ok(true);
        }
        at = nodes.get(system, at)?.next;
    }
    Ok(false)
}

/// Recursively checks whether a source LISP subtree contains any region, lease,
/// volatile/MMIO/scrub, DMA fence, inline-asm, or longjmp barrier (excluding `trap`
/// so SCEV can inspect guarded bounds checks while refusing I/O & region barriers).
pub fn subtree_has_loop_barrier(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    depth: u32,
) -> Result<bool, Error> {
    if node == NO_NODE || depth > 128 {
        return Ok(true);
    }
    let n = nodes.get(system, node)?;
    if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
        let h = tree::head(system, nodes, node)?;
        if is_loop_barrier(h.get()) {
            return Ok(true);
        }
    }
    let mut at = n.first;
    while at != NO_NODE {
        if subtree_has_loop_barrier(system, nodes, at, depth + 1)? {
            return Ok(true);
        }
        at = nodes.get(system, at)?.next;
    }
    Ok(false)
}
