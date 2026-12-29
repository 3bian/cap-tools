// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::emit::realisation::Realisation;
use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{Shape, Ty};
use crate::types::key::Key;
use crate::types::types::{BOOL, UNIT, text};

use super::atomic::Target;
use super::{Lower, Place, Value, rd};

const FETCHES: [(&[u8], &[u8]); 5] = [
    (b"add.wrap", b"fetch_add"),
    (b"sub.wrap", b"fetch_sub"),
    (b"and", b"fetch_and"),
    (b"or", b"fetch_or"),
    (b"xor", b"fetch_xor"),
];

pub(crate) const LIBRARY_COMPARTMENT: &[u8] = b"libcalls";

const SEQ_CST: i128 = 5;

const STEMS: [(&[u8], bool); 10] = [
    (b"load", true),
    (b"store", true),
    (b"exchange", true),
    (b"compare_exchange", true),
    (b"fetch_add", false),
    (b"fetch_sub", false),
    (b"fetch_and", false),
    (b"fetch_or", false),
    (b"fetch_xor", false),
    (b"fetch_nand", false),
];

impl Lower {
    fn generic_access(
        &mut self,
        system: &mut System,
        out: &mut Output,
        h: &[u8],
        target: &Target,
        p: Value,
        values: &[Value],
    ) -> Result<Value, Error> {
        let ty = target.ty;
        let align = self.info(system, ty)?.align;
        let size = Value::Reg(self.li(system, out, target.size as i128)?);
        let t = self.temporary_bounded(system, out, target.size, align)?;
        let place = Place::new(t, 0, ty);
        if h == b"reset!" {
            self.store_place(system, out, place, values[0])?;
        }
        let order = Value::Reg(self.li(system, out, SEQ_CST)?);
        let stem: &[u8] = if h == b"reset!" { b"store" } else { b"load" };
        let mut name = Key::new();
        name.put(b"__atomic_").put(stem);
        let args = [size, p, Value::Reg(t), order];
        self.helper_call(system, out, name.get(), &args, Value::Unit)?;
        if h == b"reset!" {
            return Ok(values[0]);
        }
        self.load_place(system, out, place)
    }

    pub(super) fn library_atom(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        h: &[u8],
        target: &Target,
        f: u32,
        values: &[Value],
        plain: bool,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let ty = target.ty;
        let base = self.add_offset(system, out, target.place.base, target.place.offset)?;
        let p = Value::Reg(base);
        let generic = plain && target.size > 1 && self.class(system, ty)? != b"cap";
        if generic && (h == b"deref" || h == b"reset!") {
            return self.generic_access(system, out, h, target, p, values);
        }
        let order = Value::Reg(self.li(system, out, SEQ_CST)?);
        match h {
            b"deref" => self.library_call(system, out, b"load", target, &[p, order], ty),
            b"reset!" => {
                self.library_call(system, out, b"store", target, &[p, values[0], order], UNIT)?;
                Ok(values[0])
            }
            b"reset-vals!" => {
                self.library_call(system, out, b"exchange", target, &[p, values[0], order], ty)
            }
            b"compare-and-set!" | b"compare-and-set-vals!" => {
                let (ok, seen) = self
                    .library_compare(system, out, target, p, values[0], values[1], order, true)?;
                if h == b"compare-and-set!" {
                    return Ok(ok);
                }
                self.two_values(system, out, BOOL, ok, ty, seen)
            }
            _ => self.library_swap(
                system, nodes, out, index, h, target, f, values, p, order, report,
            ),
        }
    }

    pub(super) fn library_atoms(&self) -> bool {
        self.check.realisation == Realisation::Cheriot && !self.has_extension(b"zalrsc")
    }

    fn library_call(
        &mut self,
        system: &mut System,
        out: &mut Output,
        stem: &[u8],
        target: &Target,
        args: &[Value],
        result: Ty,
    ) -> Result<Value, Error> {
        let cap = self.class(system, target.ty)? == b"cap";
        let mut name = Key::new();
        library_name(stem, target.size, cap, &mut name);
        let dest = if result == UNIT {
            Value::Unit
        } else if result == BOOL {
            Value::Reg(self.vreg())
        } else if cap {
            Value::Reg(self.cap_vreg())
        } else if self.class(system, result)? == b"pair" {
            Value::Pair(self.vreg(), self.vreg())
        } else {
            Value::Reg(self.vreg())
        };
        self.helper_call(system, out, name.get(), args, dest)?;
        match dest {
            Value::Reg(r) if result != BOOL && !cap && target.size < 4 => {
                let c = self.narrow_canonical(system, out, r, target.size, result, None)?;
                Ok(Value::Reg(c))
            }
            _ => Ok(dest),
        }
    }

    fn library_compare(
        &mut self,
        system: &mut System,
        out: &mut Output,
        target: &Target,
        p: Value,
        expected: Value,
        new: Value,
        order: Value,
        witness: bool,
    ) -> Result<(Value, Value), Error> {
        let ty = target.ty;
        let align = self.info(system, ty)?.align;
        let t = self.temporary_bounded(system, out, target.size, align)?;
        self.store_place(system, out, Place::new(t, 0, ty), expected)?;
        let args = [p, Value::Reg(t), new, order, order];
        let ok = self.library_call(system, out, b"compare_exchange", target, &args, BOOL)?;
        if !witness {
            return Ok((ok, Value::Unit));
        }
        let seen = self.load_place(system, out, Place::new(t, 0, ty))?;
        Ok((ok, seen))
    }

    fn library_swap(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        h: &[u8],
        target: &Target,
        f: u32,
        values: &[Value],
        p: Value,
        order: Value,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let ty = target.ty;
        let cap = self.class(system, ty)? == b"cap";
        let fnode = nodes.get(system, f)?;
        let mut name = [0u8; NAME_BYTES];
        let n = text(system, nodes, &fnode, &mut name)?;
        let mut fetch: &[u8] = b"";
        let mut i = 0;
        while values.len() == 1 && !cap && i < FETCHES.len() {
            if FETCHES[i].0 == &name[..n] {
                fetch = FETCHES[i].1;
            }
            i += 1;
        }
        if !fetch.is_empty() {
            let old = self.library_call(system, out, fetch, target, &[p, values[0], order], ty)?;
            let new = self.apply(system, nodes, out, f, ty, old, values, report)?;
            if new == Value::Unit {
                return Ok(Value::Unit);
            }
            if h == b"swap!" {
                return Ok(new);
            }
            return self.two_values(system, out, ty, old, ty, new);
        }
        let top = self.label();
        self.put_label(system, out, top)?;
        let old = self.library_call(system, out, b"load", target, &[p, order], ty)?;
        let new = self.apply(system, nodes, out, f, ty, old, values, report)?;
        if new == Value::Unit {
            return Ok(Value::Unit);
        }
        let (ok, _) = self.library_compare(system, out, target, p, old, new, order, false)?;
        let reg = match ok {
            Value::Reg(r) => r,
            _ => {
                self.unsupported(system, nodes, report, index, b"this atom operand")?;
                return Ok(Value::Unit);
            }
        };
        let mut ok_key = Key::new();
        rd(reg, &mut ok_key);
        let mut top_key = Key::new();
        self.label_text(top, &mut top_key);
        self.line(system, out, &[b"beq", ok_key.get(), b"zero", top_key.get()])?;
        if h == b"swap!" {
            return Ok(new);
        }
        self.two_values(system, out, ty, old, ty, new)
    }

    pub(super) fn narrow_canonical(
        &mut self,
        system: &mut System,
        out: &mut Output,
        r: u32,
        size: u64,
        ty: Ty,
        ones: Option<u32>,
    ) -> Result<u32, Error> {
        if self.info(system, ty)?.shape == Shape::Signed {
            let up = self.xlen as i128 * 8 - size as i128 * 8;
            let l = self.immediate(system, out, b"slli", r, up)?;
            return self.immediate(system, out, b"srai", l, up);
        }
        let mask = match ones {
            Some(m) => m,
            None => self.li(system, out, if size == 1 { 0xff } else { 0xffff })?,
        };
        self.register_op(system, out, b"and", r, mask)
    }
}

pub(crate) fn is_library_call(name: &[u8]) -> bool {
    match name {
        b"__absvdi2" | b"__ashldi3" | b"__ashrdi3" | b"__clzsi2" | b"__clzdi2" | b"__ctzsi2"
        | b"__ctzdi2" | b"__popcountsi2" | b"__popcountdi2" | b"__divmoddi4" | b"__divdi3"
        | b"__ffsdi2" | b"__lshrdi3" | b"__moddi3" | b"__udivdi3" | b"__umoddi3" | b"__multi3"
        | b"__addsf3" | b"__subsf3" | b"__mulsf3" | b"__divsf3" | b"__negsf2" | b"__adddf3"
        | b"__subdf3" | b"__muldf3" | b"__divdf3" | b"__negdf2" | b"__floatsisf"
        | b"__floatsidf" | b"__floatunsisf" | b"__floatunsidf" | b"__floatdisf"
        | b"__floatdidf" | b"__floatundisf" | b"__floatundidf" | b"__fixsfsi" | b"__fixdfsi"
        | b"__fixunssfsi" | b"__fixunsdfsi" | b"__fixsfdi" | b"__fixdfdi" | b"__fixunssfdi"
        | b"__fixunsdfdi" | b"__extendsfdf2" | b"__truncdfsf2" | b"__eqsf2" | b"__nesf2"
        | b"__ltsf2" | b"__lesf2" | b"__gtsf2" | b"__gesf2" | b"__unordsf2" | b"__eqdf2"
        | b"__nedf2" | b"__ltdf2" | b"__ledf2" | b"__gtdf2" | b"__gedf2" | b"__unorddf2" => {
            return true;
        }
        _ => {}
    }
    let prefix: &[u8] = b"__atomic_";
    if !name.starts_with(prefix) {
        return false;
    }
    let rest = &name[prefix.len()..];
    let mut i = 0;
    while i < STEMS.len() {
        let (stem, cap) = STEMS[i];
        if cap && rest == stem {
            return true;
        }
        if rest.len() > stem.len() + 1 && rest.starts_with(stem) && rest[stem.len()] == b'_' {
            let suffix = &rest[stem.len() + 1..];
            if suffix == b"1" || suffix == b"2" || suffix == b"4" || suffix == b"8" {
                return true;
            }
            return cap && suffix == b"cap";
        }
        i += 1;
    }
    false
}

fn library_name(stem: &[u8], size: u64, cap: bool, out: &mut Key) {
    out.put(b"__atomic_").put(stem).put(b"_");
    if cap {
        out.put(b"cap");
    } else {
        out.number(size as u128, false);
    }
}
