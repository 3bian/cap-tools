// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::rules;
use crate::trace::Provenance;
use crate::tree::{self, Short};

const BOOL: u8 = 9;

const SMALL: i128 = 127;

const TYPES: [(&[u8], u32, bool); 9] = [
    (b"", 0, false),
    (b"u8", 8, false),
    (b"u16", 16, false),
    (b"u32", 32, false),
    (b"u64", 64, false),
    (b"i8", 8, true),
    (b"i16", 16, true),
    (b"i32", 32, true),
    (b"i64", 64, true),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Folded {
    Integer(u8, i128),
    Boolean(bool),
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Value {
    ty: u8,
    v: i128,
}

fn arithmetic(op: &[u8], ty: u8, a: i128, b: i128) -> Option<i128> {
    let (base, mode) = split(op);
    let exact = match base {
        b"add" => a.checked_add(b),
        b"sub" => a.checked_sub(b),
        b"mul" => a.checked_mul(b),
        b"div" => {
            if b == 0 {
                return None;
            }
            a.checked_div(b)
        }
        b"and" | b"or" | b"xor" => {
            if ty == 0 {
                Some(match base {
                    b"and" => a & b,
                    b"or" => a | b,
                    _ => a ^ b,
                })
            } else {
                let x = a as u128;
                let y = b as u128;
                return Some(wrap(
                    ty,
                    match base {
                        b"and" => x & y,
                        b"or" => x | y,
                        _ => x ^ y,
                    },
                ));
            }
        }
        _ => return None,
    };
    if ty == 0 {
        return match exact {
            Some(v) if fits(0, v) => Some(v),
            _ => None,
        };
    }
    match mode {
        b"wrap" => {
            let x = a as u128;
            let y = b as u128;
            Some(wrap(
                ty,
                match base {
                    b"add" => x.wrapping_add(y),
                    b"sub" => x.wrapping_sub(y),
                    _ => x.wrapping_mul(y),
                },
            ))
        }
        b"trap" => match exact {
            Some(v) if fits(ty, v) => Some(v),
            _ => None,
        },
        b"sat" => match exact {
            Some(v) if v > high(ty) => Some(high(ty)),
            Some(v) if v < low(ty) => Some(low(ty)),
            Some(v) => Some(v),
            None => {
                if (a < 0) == (b < 0) {
                    Some(high(ty))
                } else {
                    Some(low(ty))
                }
            }
        },
        _ => None,
    }
}

fn compare(op: &[u8], a: i128, b: i128) -> Option<bool> {
    match op {
        b"eq" => Some(a == b),
        b"ne" => Some(a != b),
        b"lt" => Some(a < b),
        b"le" => Some(a <= b),
        b"gt" => Some(a > b),
        b"ge" => Some(a >= b),
        _ => None,
    }
}

pub fn constant_condition(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
) -> Result<Option<bool>, Error> {
    match literal(system, nodes, index)? {
        Some(v) if v.ty == BOOL => Ok(Some(v.v != 0)),
        _ => Ok(None),
    }
}

fn fits(ty: u8, v: i128) -> bool {
    if ty == 0 {
        return (0..=SMALL).contains(&v);
    }
    v >= low(ty) && v <= high(ty)
}

pub fn fold(
    system: &mut System,
    nodes: &mut Nodes,
    provenance: &mut Provenance,
    index: u32,
    op: &Short,
) -> Result<u32, Error> {
    let n = nodes.get(system, index)?;
    let first = tree::next(system, nodes, n.first)?;
    if first == NO_NODE {
        return Ok(index);
    }
    let op = op.get();
    let a_opt = literal(system, nodes, first)?;
    let folded = if op == b"not" {
        if n.children != 2 {
            return Ok(index);
        }
        let a = match a_opt {
            Some(v) => v,
            None => return Ok(index),
        };
        if a.ty == BOOL {
            Folded::Boolean(a.v == 0)
        } else if a.ty != 0 {
            Folded::Integer(a.ty, wrap(a.ty, !(a.v as u128)))
        } else {
            return Ok(index);
        }
    } else {
        if n.children != 3 {
            return Ok(index);
        }
        let second = tree::next(system, nodes, first)?;
        let b_opt = literal(system, nodes, second)?;
        let (a, b) = match (a_opt, b_opt) {
            (Some(a), Some(b)) => (a, b),
            _ => {
                if let Some(kept) = identity(
                    system, nodes, provenance, index, op, first, second, a_opt, b_opt,
                )? {
                    return Ok(kept);
                }
                return Ok(index);
            }
        };
        let bools = (a.ty == BOOL) as u8 + (b.ty == BOOL) as u8;
        if bools == 2 {
            match op {
                b"eq" => Folded::Boolean(a.v == b.v),
                b"ne" => Folded::Boolean(a.v != b.v),
                _ => return Ok(index),
            }
        } else if bools == 1 {
            return Ok(index);
        } else {
            let ty = if a.ty == 0 { b.ty } else { a.ty };
            if (a.ty != 0 && b.ty != 0 && a.ty != b.ty) || !fits(ty, a.v) || !fits(ty, b.v) {
                return Ok(index);
            }
            match compare(op, a.v, b.v) {
                Some(c) => Folded::Boolean(c),
                None => match arithmetic(op, ty, a.v, b.v) {
                    Some(v) => Folded::Integer(ty, v),
                    None => return Ok(index),
                },
            }
        }
    };
    let made = match folded {
        Folded::Boolean(b) => tree::boolean(system, nodes, NO_NODE, b)?,
        Folded::Integer(0, v) => tree::integer(system, nodes, NO_NODE, v)?,
        Folded::Integer(ty, v) => {
            let l = tree::list(system, nodes, NO_NODE, Bracket::Round)?;
            let the = tree::symbol(system, nodes, l, b"the")?;
            let t = tree::symbol(system, nodes, l, TYPES[ty as usize].0)?;
            let x = tree::integer(system, nodes, l, v)?;
            provenance.made(system, nodes, the, rules::FOLD, n.id)?;
            provenance.made(system, nodes, t, rules::FOLD, n.id)?;
            provenance.made(system, nodes, x, rules::FOLD, n.id)?;
            l
        }
    };
    provenance.made(system, nodes, made, rules::FOLD, n.id)?;
    provenance.fired(system, nodes, made, rules::FOLD)?;
    tree::replace(system, nodes, index, made)?;
    Ok(made)
}

pub fn foldable(op: &[u8]) -> bool {
    let (base, mode) = split(op);
    let arithmetic = (base == b"add" || base == b"sub" || base == b"mul" || base == b"div")
        && (mode == b"wrap" || mode == b"trap" || mode == b"sat");
    let bits = (base == b"and" || base == b"or" || base == b"xor") && mode.is_empty();
    let shift = (base == b"shl" || base == b"shr" || base == b"sar") && mode == b"mask";
    arithmetic || bits || shift || compare(op, 0, 0).is_some() || op == b"not"
}

fn high(ty: u8) -> i128 {
    let (_, bits, signed) = TYPES[ty as usize];
    if signed {
        (1i128 << (bits - 1)) - 1
    } else {
        (1i128 << bits) - 1
    }
}

#[allow(clippy::too_many_arguments)]
fn identity(
    system: &mut System,
    nodes: &mut Nodes,
    provenance: &mut Provenance,
    index: u32,
    op: &[u8],
    first: u32,
    second: u32,
    a: Option<Value>,
    b: Option<Value>,
) -> Result<Option<u32>, Error> {
    let (base, mode) = split(op);
    let kept = if let Some(bv) = b
        && bv.ty != BOOL
    {
        if (bv.v == 0
            && (base == b"add"
                || base == b"sub"
                || op == b"or"
                || op == b"xor"
                || ((base == b"shl" || base == b"shr" || base == b"sar") && mode == b"mask")))
            || (bv.v == 1 && (base == b"mul" || base == b"div"))
        {
            Some(first)
        } else {
            None
        }
    } else if let Some(av) = a
        && av.ty != BOOL
    {
        if (av.v == 0 && (base == b"add" || op == b"or" || op == b"xor"))
            || (av.v == 1 && base == b"mul")
        {
            Some(second)
        } else {
            None
        }
    } else {
        None
    };
    let kept = match kept {
        Some(k) => k,
        None => return Ok(None),
    };
    let n = nodes.get(system, index)?;
    tree::replace(system, nodes, index, kept)?;
    provenance.link(
        system,
        nodes,
        kept,
        rules::FOLD,
        n.id,
        cap_common::facts::role::Role::Merged,
    )?;
    provenance.fired(system, nodes, kept, rules::FOLD)?;
    Ok(Some(kept))
}

fn integer_value(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
) -> Result<Option<Value>, Error> {
    let n = nodes.get(system, index)?;
    if n.kind == Kind::Boolean {
        return Ok(Some(Value {
            ty: BOOL,
            v: n.value as i128,
        }));
    }
    if n.kind != Kind::Integer || n.value > u64::MAX as u128 {
        return Ok(None);
    }
    let magnitude = n.value as i128;
    let v = if n.negative { -magnitude } else { magnitude };
    let t = tree::text(system, nodes, index)?;
    let ty = suffix(t.get());
    if ty != 0 && !fits(ty, v) {
        return Ok(None);
    }
    Ok(Some(Value { ty, v }))
}

pub fn is_literal(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<bool, Error> {
    Ok(literal(system, nodes, index)?.is_some())
}

pub fn is_scalar_type(word: &[u8]) -> bool {
    type_number(word) != 0 || word == b"bool"
}

fn literal(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Option<Value>, Error> {
    let n = nodes.get(system, index)?;
    if n.kind != Kind::List {
        return integer_value(system, nodes, index);
    }
    if n.children != 3 || n.bracket != Bracket::Round {
        return Ok(None);
    }
    if tree::head(system, nodes, index)?.get() != b"the" {
        return Ok(None);
    }
    let t = tree::child(system, nodes, index, 1)?;
    let x = tree::child(system, nodes, index, 2)?;
    let name = tree::text(system, nodes, t)?;
    let ty = if name.get() == b"bool" {
        BOOL
    } else if name.get() == b"isize" || name.get() == b"usize" {
        match integer_value(system, nodes, x)? {
            Some(v) if v.ty == 0 && (v.v == 0 || v.v == 1) => {
                return Ok(Some(Value { ty: 0, v: v.v }));
            }
            _ => return Ok(None),
        }
    } else {
        type_number(name.get())
    };
    if ty == 0 {
        return Ok(None);
    }
    match integer_value(system, nodes, x)? {
        Some(v) if v.ty == 0 || v.ty == ty => {
            if ty != BOOL && !fits(ty, v.v) {
                return Ok(None);
            }
            Ok(Some(Value { ty, v: v.v }))
        }
        _ => Ok(None),
    }
}

fn low(ty: u8) -> i128 {
    let (_, bits, signed) = TYPES[ty as usize];
    if signed { -(1i128 << (bits - 1)) } else { 0 }
}

fn split(op: &[u8]) -> (&[u8], &[u8]) {
    let mut i = 0;
    while i < op.len() {
        if op[i] == b'.' {
            return (&op[..i], &op[i + 1..]);
        }
        i += 1;
    }
    (op, b"")
}

fn suffix(text: &[u8]) -> u8 {
    let s = match cap_common::lisp::atom::Atom::suffix(text) {
        Some(s) => s,
        None => return 0,
    };
    let mut i = 1;
    while i < TYPES.len() {
        if TYPES[i].0 == s {
            return i as u8;
        }
        i += 1;
    }
    0
}

pub fn type_number(word: &[u8]) -> u8 {
    let mut i = 1;
    while i < TYPES.len() {
        if TYPES[i].0 == word {
            return i as u8;
        }
        i += 1;
    }
    0
}

fn wrap(ty: u8, v: u128) -> i128 {
    let (_, bits, signed) = TYPES[ty as usize];
    let mask = if bits == 128 {
        u128::MAX
    } else {
        (1u128 << bits) - 1
    };
    let m = v & mask;
    if signed && m >= 1u128 << (bits - 1) {
        (m as i128) - (1i128 << bits)
    } else {
        m as i128
    }
}
