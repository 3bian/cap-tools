// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod lower;
pub mod value;

#[path = "atomic.rs"]
pub(crate) mod atomic;
#[path = "atomic_library.rs"]
pub(crate) mod atomic_library;
#[path = "bounds_elision.rs"]
pub(crate) mod bounds_elision;
#[path = "constructor.rs"]
mod constructor;
#[path = "control.rs"]
mod control;
#[path = "data.rs"]
mod data;
#[path = "drops.rs"]
mod drops;
#[path = "expression.rs"]
mod expression;
#[path = "extended.rs"]
mod extended;
#[path = "function.rs"]
mod function;
#[path = "include.rs"]
mod include;
#[path = "inline.rs"]
mod inline;
#[path = "memory.rs"]
mod memory;
#[path = "quad.rs"]
mod quad;
#[path = "selection.rs"]
mod selection;
#[path = "slices.rs"]
mod slices;
#[path = "variants.rs"]
mod variants;
#[path = "written.rs"]
mod written;

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

pub use crate::emit::emit::lower::Lower;
pub use crate::emit::emit::value::Value;
use crate::shape::shape::NAME_BYTES;
use crate::shape::word::Word;
use crate::types::info::Shape;
use crate::types::info::Ty;
use crate::types::key::Key;
use crate::types::types::text;

use super::rules::Record;
use super::rules::Rule;
use super::scope::SLOT_NAME;

pub const CAP_BASE: u32 = 1 << 30;
pub const VEC_BASE: u32 = 1 << 29;

const BINDINGS: usize = 8;
const CONST: usize = 20;
pub(super) const CONST_EXPRS: usize = 128;
const EMPTY: u8 = 1;
const INLINES: usize = 4096;
const INLINE_DEPTH: u32 = 16;
pub(super) const LITERALS: usize = 1024;
const LOAD_FILTER: u8 = 2;
const LOOPS: usize = 64;
pub(crate) const NO_DESCRIPTOR: u32 = u32::MAX;
const NUMBERED: usize = 10;
const RELEASE: u8 = 0;
const RENAMED: usize = 256;
const SLOT_SIZE: usize = 1 + SLOT_NAME + 8;
const STORE_FILTER: u8 = 3;
const STRIP_TAGS: u8 = 4;
const TAGS: usize = 512;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Binding {
    name: Word,
    node: u32,
    immediate: bool,
    value: i128,
    pub(crate) reg: u32,
    pub(crate) reg_hi: u32,
    text: [u8; 128],
    text_length: usize,
}

struct Expansion {
    rule: Rule,
    bindings: [Binding; BINDINGS],
    count: usize,
    dest: u32,
    dest_hi: u32,
    temps: [u32; NUMBERED],
    temps_hi: [u32; NUMBERED],
    labels: [u32; NUMBERED],
    operand: Ty,
    result: Ty,
    amount: u32,
    amount_trap: bool,
    addresses: bool,
    authority: u32,
    soft: bool,
}

#[derive(Clone, Copy)]
struct InlineReturn {
    end: u32,
    dest: Value,
    dest_slot: Option<u32>,
    ty: Ty,
    mark: usize,
}

#[derive(Clone, Copy)]
pub(crate) struct Place {
    base: u32,
    offset: u64,
    ty: Ty,
    bit: u32,
    width: u32,
    descriptor: u32,
}

impl Binding {
    pub(crate) fn new() -> Binding {
        Binding {
            name: Word::empty(),
            node: NO_NODE,
            immediate: false,
            value: 0,
            reg: 0,
            reg_hi: 0,
            text: [0; 128],
            text_length: 0,
        }
    }
}

impl Place {
    pub(crate) fn new(base: u32, offset: u64, ty: Ty) -> Place {
        Place {
            base,
            offset,
            ty,
            bit: 0,
            width: 0,
            descriptor: NO_DESCRIPTOR,
        }
    }

    pub(crate) fn with_descriptor(base: u32, offset: u64, ty: Ty, descriptor: u32) -> Place {
        Place {
            base,
            offset,
            ty,
            bit: 0,
            width: 0,
            descriptor,
        }
    }
}

fn arg_text(v: Value, out: &mut Key) {
    match v {
        Value::Pair(..) => {
            out.put(b"(pair");
        }
        Value::Reg(r) if r >= CAP_BASE => {
            out.put(b"(cap");
        }
        _ => {
            out.put(b"(int");
        }
    }
    value_text(v, out);
    out.put(b")");
}

fn attrs_is_cpp_const(system: &mut System, nodes: &mut Nodes, attrs: u32) -> Result<bool, Error> {
    let m = nodes.get(system, attrs)?;
    if !crate::shape::shape::is_map(&m) {
        return Ok(false);
    }
    let mut found_const = false;
    let mut at = m.first;
    while at != NO_NODE {
        let k = nodes.get(system, at)?;
        if k.next == NO_NODE {
            break;
        }
        let v = nodes.get(system, k.next)?;
        let mut t = [0u8; NAME_BYTES];
        let tl = text(system, nodes, &k, &mut t)?;
        if &t[..tl] == b":mut" {
            let vl = text(system, nodes, &v, &mut t)?;
            if &t[..vl] == b"true" {
                return Ok(false);
            }
        } else if &t[..tl] == b":cpp/constexpr" {
            let vl = text(system, nodes, &v, &mut t)?;
            if &t[..vl] != b"false" {
                found_const = true;
            }
        } else if &t[..tl] == b":cpp/const" && crate::shape::shape::is_vector(&v) {
            let mut item = v.first;
            while item != NO_NODE {
                let it = nodes.get(system, item)?;
                if it.kind == Kind::Integer && !it.negative && it.value == 0 {
                    found_const = true;
                    break;
                }
                item = it.next;
            }
        }
        at = v.next;
    }
    Ok(found_const)
}

fn is_cast(op: &[u8]) -> bool {
    op == b"cast" || (op.len() > 5 && &op[..5] == b"cast.")
}

pub(crate) fn linker(name: &[u8]) -> &[u8] {
    let mut i = 1;
    while i + 1 < name.len() {
        if name[i] == b'/' {
            return &name[i + 1..];
        }
        i += 1;
    }
    name
}

fn matches_imported(kind: Option<u8>) -> bool {
    kind == Some(crate::analyze::declarations::IMPORTED)
}

fn matches_scalar(shape: Shape) -> bool {
    match shape {
        Shape::Bool
        | Shape::Signed
        | Shape::Unsigned
        | Shape::Char
        | Shape::Float
        | Shape::Ptr
        | Shape::Fn
        | Shape::Label
        | Shape::Enum => true,
        Shape::Cap | Shape::Own | Shape::Lease | Shape::Sealed => true,
        _ => false,
    }
}

fn matches_value(v: Value) -> bool {
    match v {
        Value::Reg(_) | Value::Pair(..) | Value::Addr(_) => true,
        _ => false,
    }
}

fn nodes_name(system: &mut System, nodes: &mut Nodes) -> Result<([u8; NAME_BYTES], usize), Error> {
    let root = nodes.get(system, 0)?;
    let at = nodes.get(system, root.first)?.next;
    let n = nodes.get(system, at)?;
    let mut t = [0u8; NAME_BYTES];
    let l = text(system, nodes, &n, &mut t)?;
    Ok((t, l))
}

pub(crate) fn rd(n: u32, out: &mut Key) {
    if (VEC_BASE..CAP_BASE).contains(&n) {
        out.put(b"%v").number((n - VEC_BASE) as u128, false);
    } else if n >= CAP_BASE {
        out.put(b"%c").number((n - CAP_BASE) as u128, false);
    } else {
        out.put(b"%").number(n as u128, false);
    }
}

fn signed(x: i128, bits: u32) -> i128 {
    if x & (1i128 << (bits - 1)) != 0 {
        x - (1i128 << bits)
    } else {
        x
    }
}

#[allow(dead_code)]
fn unused(_: Record) {}

fn v_next(system: &mut System, nodes: &mut Nodes, at: u32) -> Result<u32, Error> {
    crate::shape::shape::next_pair(system, nodes, at)
}

fn value_text(v: Value, out: &mut Key) -> bool {
    match v {
        Value::Reg(r) => {
            out.put(b" ");
            rd(r, out);
            true
        }
        Value::Pair(lo, hi) => {
            out.put(b" ");
            rd(lo, out);
            out.put(b" ");
            rd(hi, out);
            true
        }
        _ => false,
    }
}
