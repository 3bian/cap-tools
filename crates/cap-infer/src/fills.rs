// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::contract::{PARAMS, Size};
use crate::error::Error;
use crate::function::Function;
use crate::length::NONE;
use crate::module::Module;
use crate::source::{binding_name, child, get, head, headed, integer, is_vector, next, symbol};
use crate::text::Name;

const FILLED: u8 = 0;
const GOING: u8 = 1;
const STOPPED: u8 = 2;

#[derive(Clone, Copy)]
struct Guard {
    p: Name,
    n: Name,
    i: Name,
}

impl Guard {
    fn names(&self, s: &Name) -> bool {
        *s == self.p || !self.n.is_empty() && *s == self.n || !self.i.is_empty() && *s == self.i
    }
}

struct Walk {
    guard: Guard,
    constant: i64,
    covered: u64,
    zeroed: Name,
    element_size: u64,
    record: Name,
    fields: u64,
    read: bool,
    initialized: bool,
    touched: bool,
}

impl Walk {
    fn saw(&mut self, named: bool) {
        self.read |= named;
        self.touched |= named;
    }
}

impl Function {
    pub fn find_fills(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        body: u32,
    ) -> Result<(u8, u8), Error> {
        let mut out = 0u8;
        let mut initializes = 0u8;
        let mut v = 0;
        while v < self.var_count {
            let var = self.vars[v];
            v += 1;
            if var.param == NONE
                || var.param as usize >= PARAMS
                || !var.ty.is_pointer()
                || var.ty.one
            {
                continue;
            }
            let mut w = Walk {
                guard: Guard {
                    p: var.name,
                    n: Name::new(),
                    i: Name::new(),
                },
                constant: 1,
                covered: 0,
                zeroed: Name::new(),
                element_size: var.ty.element_size,
                record: Name::new(),
                fields: 0,
                read: false,
                initialized: false,
                touched: false,
            };
            if !var.ty.element_pointer {
                w.record = var.ty.element.name();
            }
            if var.counted {
                if !var.counted_name.is_empty() {
                    w.guard.n = var.counted_name;
                    w.constant = -1;
                } else {
                    w.constant = var.counted_constant;
                }
            }
            if sequence(system, nodes, module, body, &mut w, 0)? == FILLED && !w.touched {
                out |= 1 << var.param;
            }
            if w.initialized && w.constant == 1 && w.guard.n.is_empty() {
                initializes |= 1 << var.param;
            }
        }
        Ok((out, initializes))
    }

    pub fn find_unread(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        body: u32,
    ) -> Result<u8, Error> {
        let mut out = 0u8;
        let mut v = 0;
        while v < self.var_count {
            let var = self.vars[v];
            v += 1;
            if var.param == NONE
                || var.param as usize >= PARAMS
                || !var.ty.is_pointer()
                || var.type_text.get().starts_with(b"(own ")
            {
                continue;
            }
            if var.ty.element_size == 0 && !module.has_fields(system, &var.ty.element.name())? {
                continue;
            }
            if !reads_pointee(system, nodes, body, &var.name)? {
                out |= 1 << var.param;
            }
        }
        Ok(out)
    }
}

fn reads_pointee(system: &mut System, nodes: &mut Nodes, at: u32, p: &Name) -> Result<bool, Error> {
    let mut top = at;
    while top != NO_NODE {
        let n = get(system, nodes, top)?;
        if n.kind == Kind::Symbol {
            if symbol(system, nodes, top)? == Some(*p) && !stored_place(system, nodes, top)? {
                return Ok(true);
            }
        } else if n.kind == Kind::List && reads_pointee(system, nodes, n.first, p)? {
            return Ok(true);
        }
        top = n.next;
    }
    Ok(false)
}

fn stored_place(system: &mut System, nodes: &mut Nodes, at: u32) -> Result<bool, Error> {
    let deref = get(system, nodes, at)?.parent;
    if deref == NO_NODE
        || !headed(system, nodes, deref, b"deref")?
        || child(system, nodes, deref, 1)? != at
    {
        return Ok(false);
    }
    let mut place = deref;
    loop {
        let up = get(system, nodes, place)?.parent;
        if up == NO_NODE || child(system, nodes, up, 1)? != place {
            return Ok(false);
        }
        if headed(system, nodes, up, b"field")? || headed(system, nodes, up, b"index")? {
            place = up;
            continue;
        }
        return headed(system, nodes, up, b"set!");
    }
}

fn sequence(
    system: &mut System,
    nodes: &mut Nodes,
    module: &mut Module,
    mut at: u32,
    w: &mut Walk,
    depth: u32,
) -> Result<u8, Error> {
    if depth > 64 {
        return Ok(STOPPED);
    }
    if w.constant == 0 {
        return Ok(FILLED);
    }
    while at != NO_NODE {
        let r = form(system, nodes, module, at, w, depth)?;
        if r != GOING {
            return Ok(r);
        }
        at = next(system, nodes, at)?;
    }
    Ok(GOING)
}

fn form(
    system: &mut System,
    nodes: &mut Nodes,
    module: &mut Module,
    at: u32,
    w: &mut Walk,
    depth: u32,
) -> Result<u8, Error> {
    let zeroed = w.zeroed;
    w.zeroed = Name::new();
    let h = match head(system, nodes, at)? {
        Some(h) => h,
        None => return Ok(GOING),
    };
    if h.is(b"begin") {
        let first = child(system, nodes, at, 1)?;
        return sequence(system, nodes, module, first, w, depth + 1);
    }
    if h.is(b"loc") {
        w.zeroed = zeroed;
        return Ok(GOING);
    }
    if h.is(b"let") {
        let bindings = child(system, nodes, at, 1)?;
        if !is_vector(system, nodes, bindings)? {
            return Ok(STOPPED);
        }
        let mut b = get(system, nodes, bindings)?.first;
        let mut count = 0;
        let mut zero = Name::new();
        while b != NO_NODE {
            let value = next(system, nodes, b)?;
            if value == NO_NODE {
                return Ok(STOPPED);
            }
            let (name_at, _) = binding_name(system, nodes, b)?;
            match symbol(system, nodes, name_at)? {
                Some(s) if w.guard.names(&s) => return Ok(STOPPED),
                Some(s) => {
                    if is_zero(system, nodes, value)? {
                        zero = s;
                    }
                }
                None => return Ok(STOPPED),
            }
            if !clean(system, nodes, value, &w.guard, 0)? {
                return Ok(STOPPED);
            }
            w.saw(names_p(system, nodes, value, &w.guard.p, 0)?);
            count += 1;
            b = next(system, nodes, value)?;
        }
        let body = next(system, nodes, bindings)?;
        if count == 1 && !zero.is_empty() {
            w.zeroed = zero;
            return sequence_after_zero(system, nodes, module, body, w, depth);
        }
        return sequence(system, nodes, module, body, w, depth + 1);
    }
    if h.is(b"while") && !zeroed.is_empty() && counted_loop(system, nodes, at, w, &zeroed)? {
        return Ok(FILLED);
    }
    if h.is(b"set!") {
        let place = child(system, nodes, at, 1)?;
        let value = next(system, nodes, place)?;
        if let Some(s) = symbol(system, nodes, place)? {
            if w.guard.names(&s) {
                return Ok(STOPPED);
            }
            if !clean(system, nodes, value, &w.guard, 0)? {
                return Ok(STOPPED);
            }
            w.saw(names_p(system, nodes, value, &w.guard.p, 0)?);
            if is_zero(system, nodes, value)? {
                w.zeroed = s;
            }
            return Ok(GOING);
        }
        if !clean(system, nodes, at, &w.guard, 0)? {
            return Ok(STOPPED);
        }
        stores(system, nodes, module, place, value, w)?;
        if w.constant > 0
            && w.constant <= 64
            && let Some(k) = element(system, nodes, place, &w.guard.p)?
            && k >= 0
            && k < 64
        {
            w.covered |= 1u64 << k;
            let all = if w.constant == 64 {
                u64::MAX
            } else {
                (1u64 << w.constant) - 1
            };
            if w.covered & all == all {
                return Ok(FILLED);
            }
        }
        return Ok(GOING);
    }
    if !clean(system, nodes, at, &w.guard, 0)? {
        return Ok(STOPPED);
    }
    let named = names_p(system, nodes, at, &w.guard.p, 0)?;
    w.read |= named;
    if fills_by_call(system, nodes, module, at, &h, w)? {
        return Ok(FILLED);
    }
    w.touched |= named;
    Ok(GOING)
}

fn stores(
    system: &mut System,
    nodes: &mut Nodes,
    module: &mut Module,
    place: u32,
    value: u32,
    w: &mut Walk,
) -> Result<(), Error> {
    let named = names_p(system, nodes, value, &w.guard.p, 0)?;
    w.touched |= named;
    if w.read || w.initialized {
        return Ok(());
    }
    if named {
        w.read = true;
        return Ok(());
    }
    if element(system, nodes, place, &w.guard.p)? == Some(0) {
        w.initialized = true;
        return Ok(());
    }
    let mut known = false;
    if let Some(h) = head(system, nodes, place)?
        && h.is(b"field")
        && !w.record.is_empty()
    {
        let base = child(system, nodes, place, 1)?;
        let f = next(system, nodes, base)?;
        let through = match head(system, nodes, base)? {
            Some(b) if b.is(b"deref") => child(system, nodes, base, 1)?,
            _ => base,
        };
        if is_name(system, nodes, through, &w.guard.p)?
            && let Some(name) = symbol(system, nodes, f)?
            && let Some((k, count)) = module.field_position(system, &w.record, &name)?
        {
            known = true;
            w.fields |= 1u64 << k;
            let all = if count == 64 {
                u64::MAX
            } else {
                (1u64 << count) - 1
            };
            w.initialized = w.fields == all;
        }
    }
    if !known && names_p(system, nodes, place, &w.guard.p, 0)? {
        w.read = true;
    }
    Ok(())
}

fn names_p(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    p: &Name,
    depth: u32,
) -> Result<bool, Error> {
    if at == NO_NODE {
        return Ok(false);
    }
    if depth > 256 || is_name(system, nodes, at, p)? {
        return Ok(true);
    }
    let mut c = get(system, nodes, at)?.first;
    while c != NO_NODE {
        if names_p(system, nodes, c, p, depth + 1)? {
            return Ok(true);
        }
        c = next(system, nodes, c)?;
    }
    Ok(false)
}

fn fills_by_call(
    system: &mut System,
    nodes: &mut Nodes,
    module: &mut Module,
    at: u32,
    h: &Name,
    w: &Walk,
) -> Result<bool, Error> {
    let c = match module.contracts.find(system, h)? {
        Some((_, c)) => c,
        None => return Ok(false),
    };
    let mut args = [NO_NODE; PARAMS];
    let mut count = 0;
    let mut a = child(system, nodes, at, 1)?;
    while a != NO_NODE && count < PARAMS {
        args[count] = a;
        count += 1;
        a = next(system, nodes, a)?;
    }
    let mut k = 0;
    while k < count {
        if is_name(system, nodes, args[k], &w.guard.p)?
            && covers(system, nodes, &c.writes[k], &args, count, w)?
        {
            return Ok(true);
        }
        k += 1;
    }
    Ok(false)
}

fn covers(
    system: &mut System,
    nodes: &mut Nodes,
    size: &Size,
    args: &[u32; PARAMS],
    count: usize,
    w: &Walk,
) -> Result<bool, Error> {
    if !size.present {
        return Ok(false);
    }
    if size.bytes && w.element_size != 1 {
        return Ok(false);
    }
    if size.param == NONE {
        return Ok(w.constant >= 0 && size.constant >= w.constant);
    }
    let p = size.param as usize;
    if p >= count {
        return Ok(false);
    }
    if w.constant < 0 {
        return is_name(system, nodes, args[p], &w.guard.n);
    }
    Ok(match constant(system, nodes, args[p])? {
        Some(k) => k >= w.constant,
        None => false,
    })
}

fn sequence_after_zero(
    system: &mut System,
    nodes: &mut Nodes,
    module: &mut Module,
    at: u32,
    w: &mut Walk,
    depth: u32,
) -> Result<u8, Error> {
    if at == NO_NODE {
        return Ok(GOING);
    }
    let r = form(system, nodes, module, at, w, depth + 1)?;
    if r != GOING {
        return Ok(r);
    }
    let rest = next(system, nodes, at)?;
    sequence(system, nodes, module, rest, w, depth + 1)
}

fn counted_loop(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    w: &Walk,
    i: &Name,
) -> Result<bool, Error> {
    let condition = child(system, nodes, at, 1)?;
    match head(system, nodes, condition)? {
        Some(h) if h.is(b"lt") => {}
        _ => return Ok(false),
    }
    let x = child(system, nodes, condition, 1)?;
    let bound = next(system, nodes, x)?;
    if bound == NO_NODE || next(system, nodes, bound)? != NO_NODE {
        return Ok(false);
    }
    if !is_name(system, nodes, x, i)? {
        return Ok(false);
    }
    let enough = if w.constant < 0 {
        is_name(system, nodes, bound, &w.guard.n)?
    } else {
        match constant(system, nodes, bound)? {
            Some(k) => k >= w.constant,
            None => false,
        }
    };
    if !enough {
        return Ok(false);
    }
    let mut guard = w.guard;
    guard.i = *i;
    let first = next(system, nodes, condition)?;
    if first == NO_NODE {
        return Ok(false);
    }
    let mut last = first;
    while next(system, nodes, last)? != NO_NODE {
        last = next(system, nodes, last)?;
    }
    if last == first || !steps_by_one(system, nodes, last, i)? {
        return Ok(false);
    }
    let mut stored = false;
    let mut at = first;
    while at != last {
        if !clean(system, nodes, at, &guard, 0)? {
            return Ok(false);
        }
        if stores_at(system, nodes, at, &guard.p, i, 0)? {
            stored = true;
        }
        if reads_in_loop(system, nodes, at, &guard.p, i, 0)? {
            return Ok(false);
        }
        at = next(system, nodes, at)?;
    }
    Ok(stored)
}

fn reads_in_loop(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    p: &Name,
    i: &Name,
    depth: u32,
) -> Result<bool, Error> {
    if depth > 64 {
        return Ok(true);
    }
    match head(system, nodes, at)? {
        Some(h) if h.is(b"begin") => {
            let mut c = child(system, nodes, at, 1)?;
            while c != NO_NODE {
                if reads_in_loop(system, nodes, c, p, i, depth + 1)? {
                    return Ok(true);
                }
                c = next(system, nodes, c)?;
            }
            Ok(false)
        }
        _ if stores_at(system, nodes, at, p, i, depth)? => {
            let place = child(system, nodes, at, 1)?;
            let value = next(system, nodes, place)?;
            names_p(system, nodes, value, p, 0)
        }
        _ => names_p(system, nodes, at, p, 0),
    }
}

fn steps_by_one(system: &mut System, nodes: &mut Nodes, at: u32, i: &Name) -> Result<bool, Error> {
    match head(system, nodes, at)? {
        Some(h) if h.is(b"set!") => {}
        _ => return Ok(false),
    }
    let place = child(system, nodes, at, 1)?;
    if !is_name(system, nodes, place, i)? {
        return Ok(false);
    }
    let value = next(system, nodes, place)?;
    match head(system, nodes, value)? {
        Some(h) if h.is(b"add.trap") || h.is(b"add.wrap") => {}
        _ => return Ok(false),
    }
    let a = child(system, nodes, value, 1)?;
    let b = next(system, nodes, a)?;
    let a_is_i = is_name(system, nodes, a, i)?;
    let b_is_i = is_name(system, nodes, b, i)?;
    Ok(a_is_i && constant(system, nodes, b)? == Some(1)
        || b_is_i && constant(system, nodes, a)? == Some(1))
}

fn stores_at(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    p: &Name,
    i: &Name,
    depth: u32,
) -> Result<bool, Error> {
    if depth > 64 {
        return Ok(false);
    }
    match head(system, nodes, at)? {
        Some(h) if h.is(b"begin") => {
            let mut c = child(system, nodes, at, 1)?;
            while c != NO_NODE {
                if stores_at(system, nodes, c, p, i, depth + 1)? {
                    return Ok(true);
                }
                c = next(system, nodes, c)?;
            }
            Ok(false)
        }
        Some(h) if h.is(b"set!") => {
            let place = child(system, nodes, at, 1)?;
            match head(system, nodes, place)? {
                Some(ph) if ph.is(b"index") => {}
                _ => return Ok(false),
            }
            let base = child(system, nodes, place, 1)?;
            let index = next(system, nodes, base)?;
            let on_p = is_name(system, nodes, base, p)?;
            let index = bare(system, nodes, index)?;
            let at_i = is_name(system, nodes, index, i)?;
            Ok(on_p && at_i)
        }
        _ => Ok(false),
    }
}

fn element(
    system: &mut System,
    nodes: &mut Nodes,
    place: u32,
    p: &Name,
) -> Result<Option<i64>, Error> {
    let h = match head(system, nodes, place)? {
        Some(h) => h,
        None => return Ok(None),
    };
    let base = child(system, nodes, place, 1)?;
    if !is_name(system, nodes, base, p)? {
        return Ok(None);
    }
    if h.is(b"deref") {
        return Ok(Some(0));
    }
    if h.is(b"index") {
        let k = next(system, nodes, base)?;
        return constant(system, nodes, k);
    }
    Ok(None)
}

fn bare(system: &mut System, nodes: &mut Nodes, mut at: u32) -> Result<u32, Error> {
    let mut depth = 0;
    while depth < 8 {
        match head(system, nodes, at)? {
            Some(h) if h.is(b"the") || h.is(b"cast") => {
                at = child(system, nodes, at, 2)?;
            }
            _ => return Ok(at),
        }
        depth += 1;
    }
    Ok(at)
}

fn constant(system: &mut System, nodes: &mut Nodes, at: u32) -> Result<Option<i64>, Error> {
    if at == NO_NODE {
        return Ok(None);
    }
    let b = bare(system, nodes, at)?;
    integer(system, nodes, b)
}

fn is_name(system: &mut System, nodes: &mut Nodes, at: u32, name: &Name) -> Result<bool, Error> {
    if at == NO_NODE || name.is_empty() {
        return Ok(false);
    }
    Ok(match symbol(system, nodes, at)? {
        Some(s) => s == *name,
        None => false,
    })
}

fn is_zero(system: &mut System, nodes: &mut Nodes, at: u32) -> Result<bool, Error> {
    Ok(constant(system, nodes, at)? == Some(0))
}

fn clean(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    guard: &Guard,
    depth: u32,
) -> Result<bool, Error> {
    if at == NO_NODE {
        return Ok(true);
    }
    if depth > 256 {
        return Ok(false);
    }
    let h = match head(system, nodes, at)? {
        Some(h) => h,
        None => {
            let n = get(system, nodes, at)?;
            let mut c = n.first;
            while c != NO_NODE {
                if !clean(system, nodes, c, guard, depth + 1)? {
                    return Ok(false);
                }
                c = next(system, nodes, c)?;
            }
            return Ok(true);
        }
    };
    if h.is(b"return")
        || h.is(b"go")
        || h.is(b"go-indirect")
        || h.is(b"tagbody")
        || h.is(b"asm")
        || h.is(b"break")
        || h.is(b"continue")
    {
        return Ok(false);
    }
    if h.is(b"set!") || h.is(b"addr-of") {
        let a = child(system, nodes, at, 1)?;
        if let Some(s) = symbol(system, nodes, a)?
            && guard.names(&s)
        {
            return Ok(false);
        }
    }
    if h.is(b"let") {
        let bindings = child(system, nodes, at, 1)?;
        let mut b = get(system, nodes, bindings)?.first;
        while b != NO_NODE {
            let (name_at, _) = binding_name(system, nodes, b)?;
            if let Some(s) = symbol(system, nodes, name_at)?
                && guard.names(&s)
            {
                return Ok(false);
            }
            b = next(system, nodes, b)?;
            if b != NO_NODE {
                b = next(system, nodes, b)?;
            }
        }
    }
    let mut c = child(system, nodes, at, 1)?;
    while c != NO_NODE {
        if !clean(system, nodes, c, guard, depth + 1)? {
            return Ok(false);
        }
        c = next(system, nodes, c)?;
    }
    Ok(true)
}
