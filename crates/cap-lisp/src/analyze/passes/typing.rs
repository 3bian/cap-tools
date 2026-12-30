// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[path = "contracts.rs"]
mod contracts;
#[path = "memory.rs"]
mod memory;
#[path = "variants.rs"]
mod variants;

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::quote::Quote;
use cap_common::system::system::System;
use cap_common::text::words::one_of;

use crate::analyze::analyze::Check;
use crate::analyze::declarations::Value;
use crate::facts::Facts;
use crate::report::Report;
use crate::shape::message::Message;
use crate::shape::shape;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{ATOM, DECIMAL, Field, INTEGER, Info, NO_WORD, READ, Shape, Ty, UNKNOWN};
use crate::types::types::{
    BOOL, FROM, INTCAP, NEVER, Parsed, REGIONS, STR, U8, UINTCAP, UNIT, USIZE, text,
};

const ARITHMETIC: [&[u8]; 11] = [
    b"add", b"sub", b"mul", b"div", b"rem", b"and", b"or", b"xor", b"shl", b"shr", b"sar",
];

const COMPARE: [&[u8]; 6] = [b"eq", b"ne", b"lt", b"le", b"gt", b"ge"];

impl Check {
    pub(crate) fn add_attribute(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
        key: &[u8],
        value: u64,
    ) -> Result<(), Error> {
        crate::shape::shape::add_entry(system, nodes, map, key, value)?;
        self.edited = true;
        Ok(())
    }

    fn argument(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        n: u32,
    ) -> Result<u32, Error> {
        let mut at = nodes.get(system, node.first)?.next;
        let mut i = 0;
        while at != NO_NODE && i < n {
            at = nodes.get(system, at)?.next;
            i += 1;
        }
        Ok(at)
    }

    pub(crate) fn array_of(&mut self, system: &mut System, ty: Ty) -> Result<Ty, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL || ty == NEVER {
            return Ok(UNKNOWN);
        }
        let info = self.types.info(system, ty)?;
        let a = match info.shape {
            Shape::Array => ty,
            Shape::Ptr | Shape::Own | Shape::Lease if info.element != UNKNOWN => info.element,
            _ => return Ok(UNKNOWN),
        };
        if self.types.info(system, a)?.shape == Shape::Array {
            return Ok(a);
        }
        Ok(UNKNOWN)
    }

    fn authority_from_first(
        &mut self,
        system: &mut System,
        first: Ty,
        other: Ty,
    ) -> Result<bool, Error> {
        if first != UINTCAP && first != INTCAP {
            return Ok(false);
        }
        if other == INTEGER {
            return Ok(true);
        }
        if other == UNKNOWN || other == DECIMAL {
            return Ok(false);
        }
        let info = self.types.info(system, other)?;
        Ok(info.integral() && !info.caps)
    }

    fn binding(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let head = nodes.get(system, node.first)?;
        if head.next == NO_NODE {
            return Ok(UNKNOWN);
        }
        let bindings = nodes.get(system, head.next)?;
        if !crate::shape::shape::is_vector(&bindings) || bindings.children % 2 != 0 {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                head.next,
                &[b"bindings are a vector [name expr, ...]; a typed one is [name (the T expr)]"],
            )?;
            return Ok(UNKNOWN);
        }
        let mark = self.typed.mark();
        let mut at = bindings.first;
        while at != NO_NODE {
            let value_at = nodes.get(system, at)?.next;
            let (name_at, _, is_ghost) = crate::shape::shape::binding_name_any(system, nodes, at)?;
            let name = nodes.get(system, name_at)?;
            let mut t = [0u8; NAME_BYTES];
            let n = text(system, nodes, &name, &mut t)?;
            if name.kind != Kind::Symbol {
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E002",
                    at,
                    &[b"a binding name is a symbol"],
                )?;
            }
            if self.is_the(system, nodes, value_at)? {
                self.atom_place = value_at;
            }
            if is_ghost {
                self.ghost_depth += 1;
            }
            let have = self.type_of(system, nodes, value_at, report)?;
            if is_ghost {
                self.ghost_depth -= 1;
            }
            let ty = if have == INTEGER || have == DECIMAL {
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E004",
                    at,
                    &[
                        b"the type of `",
                        &t[..n],
                        b"` is not known; write [",
                        &t[..n],
                        b" (the TYPE value)]",
                    ],
                )?;
                UNKNOWN
            } else {
                let typed_literal = {
                    let v = nodes.get(system, value_at)?;
                    let mut t = [0u8; NAME_BYTES];
                    let n = text(system, nodes, &v, &mut t)?;
                    (v.kind == Kind::Integer || v.kind == Kind::Decimal)
                        && cap_common::lisp::atom::Atom::suffix(&t[..n]).is_some()
                };
                if !is_ghost
                    && have != UNKNOWN
                    && !typed_literal
                    && !self.is_the(system, nodes, value_at)?
                {
                    self.write_type(system, nodes, at, have)?;
                }
                have
            };
            let def = self.fact_def(system, nodes, at, &t[..n], b"local")?;
            if is_ghost {
                self.typed.bind_ghost(&t[..n], ty, def);
            } else {
                self.typed.bind_def(&t[..n], ty, def);
            }
            self.leases.note(system, at, ty)?;
            at = crate::shape::shape::next_pair(system, nodes, at)?;
        }
        let ty = self.type_from(system, nodes, bindings.next, report)?;
        self.typed.leave(mark);
        Ok(ty)
    }

    fn call(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        h: &[u8],
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let head = nodes.get(system, node.first)?;
        let mut resolved = [0u8; NAME_BYTES];
        let mut resolved_len = h.len();
        resolved[..resolved_len].copy_from_slice(h);
        if let Some((impl_buf, impl_len)) = self.provider_for_name(system, h)? {
            resolved[..impl_len].copy_from_slice(&impl_buf[..impl_len]);
            resolved_len = impl_len;
        }
        let target = &resolved[..resolved_len];
        let mut value = self.declarations.value(system, target);
        if let Ok(None) = value
            && self.find_method(system, nodes, node.first, target, report)?
        {
            value = self.declarations.value(system, target);
        }
        let value = match value {
            Ok(Some(v)) if v.function => v,
            Ok(_) => {
                self.type_from(system, nodes, head.next, report)?;
                return Ok(UNKNOWN);
            }
            Err(e) => return Err(Error::Window(e)),
        };
        let mut name = [0u8; NAME_BYTES];
        name[..resolved_len].copy_from_slice(target);
        let h = &name[..resolved_len];
        if let Some(f) = self.facts.as_mut() {
            f.calls(system, node, h)?;
            f.reference(system, &head, h, b"function", 0)?;
        }
        let passed = node.children - 1;
        if passed != value.params && !(value.variadic && passed > value.params) {
            let mut want = crate::types::key::Key::new();
            want.number(value.params as u128, false);
            let mut got = crate::types::key::Key::new();
            got.number(passed as u128, false);
            self.type_error(
                system,
                nodes,
                report,
                b"E005",
                node.first,
                &[
                    b"`",
                    h,
                    b"` takes ",
                    want.get(),
                    b" arguments; this call passes ",
                    got.get(),
                ],
            )?;
            self.type_from(system, nodes, head.next, report)?;
            self.check_call_contracts(system, nodes, node.first, h, head.next, report)?;
            return Ok(value.ty);
        }
        let mut at = head.next;
        let mut i = 0;
        while at != NO_NODE {
            let have = self.type_of(system, nodes, at, report)?;
            if i < value.params {
                let want = self.types.field(system, value.first + i as u64)?.ty;
                self.expect(system, nodes, at, have, want, report)?;
            } else if have == DECIMAL || self.is_f32(system, have)? {
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    at,
                    &[b"a variadic argument is not converted: write (the f64 x) or (cast f64 x), as C passes a double"],
                )?;
            }
            i += 1;
            at = nodes.get(system, at)?.next;
        }
        self.check_call_contracts(system, nodes, node.first, h, head.next, report)?;
        Ok(value.ty)
    }

    pub(crate) fn expect(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        have: Ty,
        want: Ty,
        report: &mut Report,
    ) -> Result<(), Error> {
        if have == UNKNOWN || want == UNKNOWN || have == want || have == NEVER {
            return Ok(());
        }
        let w = self.types.info(system, want)?;
        if have == self.types.nil {
            if w.shape == Shape::Ptr || w.shape == Shape::Fn {
                return Ok(());
            }
            let mut wt = [0u8; 512];
            let wn = self.type_name(system, want, &mut wt)?;
            return self.type_error(
                system,
                nodes,
                report,
                b"E005",
                index,
                &[
                    b"nil is the null pointer; ",
                    &wt[..wn],
                    b" is not a pointer or fn type",
                ],
            );
        }
        if w.mode >= ATOM {
            return self.expect(system, nodes, index, have, w.element, report);
        }
        if w.shape == Shape::Array && have != INTEGER && have != DECIMAL {
            if have == STR && w.element == U8 && nodes.get(system, index)?.kind == Kind::Text {
                return Ok(());
            }
            let h = self.types.info(system, have)?;
            let we = self.types.info(system, w.element)?;
            if h.shape == Shape::Array && h.count == w.count && we.mode >= ATOM {
                return self.expect(system, nodes, index, h.element, we.element, report);
            }
        }
        if w.shape == Shape::Slice && w.mode == READ && have != INTEGER && have != DECIMAL {
            let h = self.types.info(system, have)?;
            if h.shape == Shape::Slice
                && !h.text
                && !w.text
                && self.types.alike(system, h.element, w.element)?
            {
                return Ok(());
            }
        }
        if have != INTEGER && have != DECIMAL && self.types.alike(system, have, want)? {
            return Ok(());
        }
        if w.shape == Shape::Lease && have != INTEGER && have != DECIMAL {
            if have == STR && w.mode == READ {
                let we = self.types.info(system, w.element)?;
                if we.shape == Shape::Slice && we.element == U8 {
                    return Ok(());
                }
            }
            let h = self.types.info(system, have)?;
            if h.shape == Shape::Lease && (h.mode == w.mode || w.mode == READ) {
                if self.types.alike(system, h.element, w.element)? {
                    return Ok(());
                }
                let we = self.types.info(system, w.element)?;
                let he = self.types.info(system, h.element)?;
                if h.element == self.types.nil
                    && (we.shape == Shape::Ptr || we.shape == Shape::Own || we.shape == Shape::Cap)
                {
                    return Ok(());
                }
                if we.shape == Shape::Slice
                    && he.shape == Shape::Slice
                    && we.mode == READ
                    && !we.text
                    && !he.text
                    && self.types.alike(system, he.element, we.element)?
                {
                    return Ok(());
                }
            }
        }
        let mut wt = [0u8; 512];
        let wn = self.type_name(system, want, &mut wt)?;
        if have == INTEGER {
            if !w.integral() {
                return self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    index,
                    &[b"expected ", &wt[..wn], b", found an integer number"],
                );
            }
            let node = nodes.get(system, index)?;
            if node.kind == Kind::Integer && !w.fits(node.value, node.negative) {
                return self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    index,
                    &[b"this number does not fit ", &wt[..wn]],
                );
            }
            return Ok(());
        }
        if have == DECIMAL {
            if w.shape != Shape::Float {
                return self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    index,
                    &[b"expected ", &wt[..wn], b", found a decimal number"],
                );
            }
            return Ok(());
        }
        if have == UNIT && self.partial_switch == index {
            return self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    index,
                    &[
                        b"expected ",
                        &wt[..wn],
                        b", but this switch gives no value: every clause must give the same type, and it needs a default or, on a variant's tag, a case for every case of the variant",
                    ],
                );
        }
        let mut ht = [0u8; 512];
        let hn = self.type_name(system, have, &mut ht)?;
        self.type_error(
            system,
            nodes,
            report,
            b"E005",
            index,
            &[b"expected ", &wt[..wn], b", found ", &ht[..hn]],
        )
    }

    fn fn_value_call(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        ft: Ty,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let info = self.types.info(system, ft)?;
        self.type_of(system, nodes, node.first, report)?;
        let passed = node.children - 1;
        let bad_arity = if info.variadic {
            passed < info.fields
        } else {
            passed != info.fields
        };
        if bad_arity {
            let mut want = crate::types::key::Key::new();
            want.number(info.fields as u128, false);
            let mut got = crate::types::key::Key::new();
            got.number(passed as u128, false);
            self.type_error(
                system,
                nodes,
                report,
                b"E005",
                node.first,
                &[
                    b"this function value takes ",
                    want.get(),
                    b" arguments; this call passes ",
                    got.get(),
                ],
            )?;
        }
        let mut at = nodes.get(system, node.first)?.next;
        let mut i = 0u64;
        while at != NO_NODE {
            let have = self.type_of(system, nodes, at, report)?;
            if i < info.fields as u64 {
                let want = self.types.part(system, info.first + i)?.ty;
                self.expect(system, nodes, at, have, want, report)?;
            }
            i += 1;
            at = nodes.get(system, at)?.next;
        }
        Ok(info.element)
    }

    fn if_some(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head: &Node,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let at = head.next;
        let b = if at == NO_NODE {
            None
        } else {
            Some(nodes.get(system, at)?)
        };
        let b = match b {
            Some(b) if crate::shape::shape::is_vector(&b) && b.children == 2 => b,
            _ => {
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    if at == NO_NODE { head.parent } else { at },
                    &[b"(if-some [name option] then else)"],
                )?;
                return Ok(UNKNOWN);
            }
        };
        let name = nodes.get(system, b.first)?;
        let mut t = [0u8; NAME_BYTES];
        let n = text(system, nodes, &name, &mut t)?;
        let et = self.type_of(system, nodes, b.last, report)?;
        let inner = match self.lease_binder(system, nodes, b.last)? {
            Some(write) if et != UNKNOWN => {
                let ot = self.types.info(system, et)?.element;
                let x = nodes.get(system, b.last)?.last;
                let payload = self.option_element(system, nodes, x, ot, b"if-some", report)?;
                if payload == UNKNOWN {
                    UNKNOWN
                } else {
                    self.types.lease(system, payload, write)?
                }
            }
            Some(_) => UNKNOWN,
            None => self.option_element(system, nodes, b.last, et, b"if-some", report)?,
        };
        let mark = self.typed.mark();
        let def = self.fact_def(system, nodes, b.first, &t[..n], b"local")?;
        self.typed.bind_def(&t[..n], inner, def);
        self.leases.note(system, b.first, inner)?;
        let then = b.next;
        if then == NO_NODE {
            self.typed.leave(mark);
            return Ok(UNIT);
        }
        let a = self.type_of(system, nodes, then, report)?;
        self.typed.leave(mark);
        let other = nodes.get(system, then)?.next;
        if other == NO_NODE {
            return Ok(UNIT);
        }
        let c = self.type_of(system, nodes, other, report)?;
        let rest = nodes_next(system, nodes, other)?;
        self.type_from(system, nodes, rest, report)?;
        Ok(if a == c {
            a
        } else if a == NEVER {
            c
        } else if c == NEVER {
            a
        } else if a == INTEGER && c != UNKNOWN {
            c
        } else if c == INTEGER && a != UNKNOWN {
            a
        } else {
            UNKNOWN
        })
    }

    fn include_bytes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        head: &Node,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let at = head.next;
        let arg = if at == NO_NODE {
            None
        } else {
            Some(nodes.get(system, at)?)
        };
        let arg = match arg {
            Some(a) if a.kind == Kind::Text && a.next == NO_NODE => a,
            _ => {
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E002",
                    index,
                    &[b"the form is (include-bytes \"path\")"],
                )?;
                return Ok(UNKNOWN);
            }
        };
        let mut written = [0u8; crate::analyze::inputs::PATH];
        let wl = nodes.text(system, &arg, &mut written)?;
        let wl = wl.min(crate::analyze::inputs::PATH);
        let mut path = [0u8; crate::analyze::inputs::PATH];
        let mut pl = match self.inputs.resolve(&written[..wl], &mut path) {
            Some(n) => n,
            None => {
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"C006",
                    at,
                    &[b"the path is too long"],
                )?;
                return Ok(UNKNOWN);
            }
        };
        let (length, hash) = match crate::analyze::inputs::digest(system, &path[..pl]) {
            Some(d) => d,
            None => {
                let mut loc_path = [0u8; crate::analyze::inputs::PATH];
                let found_loc = match self.inputs.resolve_loc(&written[..wl], &mut loc_path) {
                    Some(ln) => match crate::analyze::inputs::digest(system, &loc_path[..ln]) {
                        Some(d) => {
                            path[..ln].copy_from_slice(&loc_path[..ln]);
                            pl = ln;
                            Some(d)
                        }
                        None => None,
                    },
                    None => None,
                };
                match found_loc {
                    Some(d) => d,
                    None => {
                        self.type_error(
                            system,
                            nodes,
                            report,
                            b"C006",
                            at,
                            &[b"`", &path[..pl], b"` cannot be read"],
                        )?;
                        return Ok(UNKNOWN);
                    }
                }
            }
        };
        if pl != wl || path[..pl] != written[..wl] {
            let mut found = arg;
            found.text = nodes.add_value(system, &path[..pl])?;
            found.text_length = pl as u64;
            nodes.set(system, at, &found)?;
            self.edited = true;
        }
        if let Some(f) = self.facts.as_mut() {
            f.input(system, &path[..pl], length, hash)?;
        }
        self.types.bytes(system, length)
    }

    fn is_f32(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL || ty == NEVER {
            return Ok(false);
        }
        let info = self.types.info(system, ty)?;
        Ok(info.shape == Shape::Float && info.size == 4)
    }

    fn is_float(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        if ty == DECIMAL {
            return Ok(true);
        }
        if ty == UNKNOWN || ty == INTEGER || ty == NEVER {
            return Ok(false);
        }
        Ok(self.types.info(system, ty)?.shape == Shape::Float)
    }

    fn is_integral(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        if ty == INTEGER || ty == UNKNOWN || ty == NEVER {
            return Ok(true);
        }
        Ok(self.types.info(system, ty)?.integral())
    }

    fn is_the(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Error> {
        let v = nodes.get(system, index)?;
        if v.kind != Kind::List || v.first == NO_NODE {
            return Ok(false);
        }
        let h = nodes.get(system, v.first)?;
        nodes.is(system, &h, b"the")
    }

    fn label_in_scope(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
        label: &Node,
    ) -> Result<bool, Error> {
        let mut want = [0u8; NAME_BYTES];
        let wl = text(system, nodes, label, &mut want)?;
        let mut up = nodes.get(system, at)?.parent;
        while up != NO_NODE {
            let p = nodes.get(system, up)?;
            if p.kind == Kind::List && p.first != NO_NODE {
                let h = nodes.get(system, p.first)?;
                if nodes.is(system, &h, b"tagbody")? {
                    let mut c = h.next;
                    while c != NO_NODE {
                        let cn = nodes.get(system, c)?;
                        if cn.kind == Kind::Symbol && nodes.is(system, &cn, &want[..wl])? {
                            return Ok(true);
                        }
                        c = cn.next;
                    }
                }
            }
            up = p.parent;
        }
        Ok(false)
    }

    pub(crate) fn lease_binder(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
    ) -> Result<Option<bool>, Error> {
        let n = nodes.get(system, at)?;
        if n.kind != Kind::List || n.children != 2 {
            return Ok(None);
        }
        let h = nodes.get(system, n.first)?;
        if nodes.is(system, &h, b"borrow-mut")? {
            return Ok(Some(true));
        }
        if nodes.is(system, &h, b"borrow")? {
            return Ok(Some(false));
        }
        Ok(None)
    }

    fn literal_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let node = nodes.get(system, index)?;
        let untyped = if node.kind == Kind::Integer {
            INTEGER
        } else {
            DECIMAL
        };
        let mut t = [0u8; NAME_BYTES];
        let n = text(system, nodes, &node, &mut t)?;
        let suffix = match cap_common::lisp::atom::Atom::suffix(&t[..n]) {
            Some(s) => s,
            None => return Ok(untyped),
        };
        let mut i = 0;
        while i < crate::types::types::BUILT_IN.len() {
            if crate::types::types::BUILT_IN[i] == suffix {
                let ty = i as Ty;
                self.expect(system, nodes, index, untyped, ty, report)?;
                return Ok(ty);
            }
            i += 1;
        }
        self.type_error(
            system,
            nodes,
            report,
            b"E004",
            index,
            &[b"`", suffix, b"` is not a type this target has"],
        )?;
        Ok(UNKNOWN)
    }

    fn make(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head: &Node,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        if head.next == NO_NODE {
            self.type_error(
                system,
                nodes,
                report,
                b"E005",
                head.parent,
                &[b"(make TYPE part...) needs a type"],
            )?;
            return Ok(UNKNOWN);
        }
        let ty = self.read_type(system, nodes, head.next, report)?;
        let first = nodes_next(system, nodes, head.next)?;
        if ty == UNKNOWN {
            self.type_from(system, nodes, first, report)?;
            return Ok(UNKNOWN);
        }
        let info = self.types.info(system, ty)?;
        let mut tt = [0u8; 512];
        let tn = self.types.text(system, ty, &mut tt)?;
        let mut count = 0u64;
        let mut at = first;
        while at != NO_NODE {
            count += 1;
            at = nodes.get(system, at)?.next;
        }
        if info.shape == Shape::Variant {
            return self.make_variant(system, nodes, head, ty, first, count, report);
        }
        match info.shape {
            Shape::Record | Shape::Union => {
                let mut given = [0u64; 16];
                let mut entries = NO_NODE;
                let mut made = count == 0;
                if count == 1 {
                    let map = nodes.get(system, first)?;
                    made = shape::is_map(&map) && map.children % 2 == 0;
                    entries = map.first;
                }
                if !made {
                    self.type_error(
                        system,
                        nodes,
                        report,
                        b"E005",
                        if count == 0 { head.parent } else { first },
                        &[b"a record is made from a map, (make T {:field value, ...})"],
                    )?;
                    let mut at = first;
                    while at != NO_NODE {
                        self.type_from(system, nodes, at, report)?;
                        at = nodes.get(system, at)?.next;
                    }
                    return Ok(ty);
                }
                let mut at = entries;
                while at != NO_NODE {
                    let name = nodes.get(system, at)?;
                    let value = name.next;
                    let mut t = [0u8; NAME_BYTES];
                    let n = text(system, nodes, &name, &mut t)?;
                    if name.kind != Kind::Symbol || n < 2 || t[0] != b':' {
                        self.type_error(
                            system,
                            nodes,
                            report,
                            b"E005",
                            at,
                            &[b"a record's field is a keyword, :field"],
                        )?;
                        self.type_of(system, nodes, value, report)?;
                        at = shape::next_pair(system, nodes, at)?;
                        continue;
                    }
                    let field = &t[1..n];
                    let mut i = 0;
                    let mut found = None;
                    while i < info.fields as u64 {
                        let f = self.types.field(system, info.first + i)?;
                        if f.name == self.types.find_word(system, field)? {
                            found = Some((i, f.ty, f.ghost));
                            break;
                        }
                        i += 1;
                    }
                    match found {
                        Some((i, fty, fghost)) => {
                            if i < 1024 {
                                let (w, b) = ((i / 64) as usize, i % 64);
                                if given[w] & (1 << b) != 0 {
                                    self.type_error(
                                        system,
                                        nodes,
                                        report,
                                        b"E005",
                                        at,
                                        &[b"field `", field, b"` is given twice"],
                                    )?;
                                }
                                given[w] |= 1 << b;
                            }
                            if self.wrapped(system, fty)?.is_some() {
                                self.atom_place = value;
                            }
                            if fghost {
                                self.ghost_depth += 1;
                            }
                            let have = self.type_of(system, nodes, value, report)?;
                            if fghost {
                                self.ghost_depth -= 1;
                            }
                            self.expect(system, nodes, value, have, fty, report)?;
                        }
                        None => {
                            self.type_error(
                                system,
                                nodes,
                                report,
                                b"E005",
                                at,
                                &[b"`", &tt[..tn], b"` has no field `", field, b"`"],
                            )?;
                            self.type_of(system, nodes, value, report)?;
                        }
                    }
                    at = shape::next_pair(system, nodes, at)?;
                }
                if info.shape == Shape::Union {
                    let mut n = 0;
                    let mut gi = 0;
                    while gi < given.len() {
                        n += given[gi].count_ones();
                        gi += 1;
                    }
                    if n > 1 {
                        self.type_error(
                            system,
                            nodes,
                            report,
                            b"E005",
                            head.parent,
                            &[
                                b"(make ",
                                &tt[..tn],
                                b" ...) gives more than one field of a union",
                            ],
                        )?;
                    }
                    return Ok(ty);
                }
                let mut i = 0;
                while i < info.fields as u64 && i < 1024 {
                    if given[(i / 64) as usize] & (1 << (i % 64)) == 0 {
                        let f = self.types.field(system, info.first + i)?;
                        if f.ghost || self.types.zeroable(system, f.ty)? {
                            i += 1;
                            continue;
                        }
                        let mut fname = [0u8; NAME_BYTES];
                        let fl = self.types.field_name(system, &f, &mut fname)?;
                        self.type_error(
                            system,
                            nodes,
                            report,
                            b"E005",
                            head.parent,
                            &[
                                b"(make ",
                                &tt[..tn],
                                b" ...) gives no value for field `",
                                &fname[..fl],
                                b"`, whose type cannot be zero",
                            ],
                        )?;
                    }
                    i += 1;
                }
            }
            Shape::Array | Shape::Tuple | Shape::Option => {
                let (want, what): (u64, &[u8]) = match info.shape {
                    Shape::Array => (info.count, b"elements"),
                    Shape::Tuple => (info.fields as u64, b"elements"),
                    _ => (if count == 0 { 0 } else { 1 }, b"value, or none"),
                };
                let short = info.shape == Shape::Array
                    && count < want
                    && self.types.zeroable(system, info.element)?;
                let fam = info.shape == Shape::Array && info.count == 0;
                if count != want && !short && !fam {
                    let mut k = crate::types::key::Key::new();
                    k.put(b"(make ").put(&tt[..tn]).put(b" ...) takes ");
                    if info.shape == Shape::Option {
                        k.put(b"one value, or none for empty");
                    } else {
                        k.number(want as u128, false).put(b" ").put(what);
                    }
                    k.put(b"; this gives ").number(count as u128, false);
                    let mut m = Message::new();
                    m.put(k.get());
                    self.error(system, nodes, report, b"E005", head.parent, &mut m)?;
                }
                let mut i = 0u64;
                let mut at = first;
                while at != NO_NODE {
                    let want = match info.shape {
                        Shape::Tuple if i < info.fields as u64 => {
                            self.types.part(system, info.first + i)?.ty
                        }
                        Shape::Tuple => UNKNOWN,
                        _ => info.element,
                    };
                    let have = self.type_of(system, nodes, at, report)?;
                    if want != UNKNOWN {
                        self.expect(system, nodes, at, have, want, report)?;
                    }
                    i += 1;
                    at = nodes.get(system, at)?.next;
                }
            }
            _ => {
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    head.next,
                    &[
                        b"`make` builds a record, array, tuple or option; `",
                        &tt[..tn],
                        b"` is none of these",
                    ],
                )?;
                self.type_from(system, nodes, first, report)?;
                return Ok(UNKNOWN);
            }
        }
        Ok(ty)
    }

    fn names_type_or_label(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        word: &[u8],
    ) -> Result<bool, Error> {
        if crate::types::types::Types::is_built_in(word) || self.types.user(system, word)?.is_some()
        {
            return Ok(true);
        }
        if node.parent != NO_NODE {
            let p = nodes.get(system, node.parent)?;
            if p.kind == Kind::List && p.first != NO_NODE {
                let h = nodes.get(system, p.first)?;
                if nodes.is(system, &h, b"tagbody")? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn no_more(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        last: u32,
        shape: &[u8],
        report: &mut Report,
    ) -> Result<(), Error> {
        let extra = nodes.get(system, last)?.next;
        if extra != NO_NODE {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                extra,
                &[b"an operand too many; the form is ", shape],
            )?;
        }
        Ok(())
    }

    pub(crate) fn not_frozen(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        place: u32,
        report: &mut Report,
    ) -> Result<(), Error> {
        let mut at = place;
        loop {
            let n = nodes.get(system, at)?;
            let mut t = [0u8; NAME_BYTES];
            if n.kind == Kind::Symbol {
                let l = text(system, nodes, &n, &mut t)?;
                if self.locals.ty(&t[..l]).is_some() {
                    return Ok(());
                }
                let scope = match self.declarations.frozen(system, &t[..l]) {
                    Ok(s) => s,
                    Err(e) => return Err(Error::Window(e)),
                };
                if scope == 0 || scope == self.types.scope {
                    return Ok(());
                }
                let mut module = [0u8; NAME_BYTES];
                let ml = self.module_of_scope(scope, &mut module);
                return self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    place,
                    &[
                        b"`",
                        &t[..l],
                        b"` is a global of module `",
                        &module[..ml],
                        b"` without {:mut true}, so this module may not write it (set!, borrow-mut, addr-of); read it, or borrow it",
                    ],
                );
            }
            if n.kind != Kind::List || n.first == NO_NODE {
                return Ok(());
            }
            let head = nodes.get(system, n.first)?;
            let l = text(system, nodes, &head, &mut t)?;
            at = match &t[..l] {
                b"field" | b"index" | b"subslice" if head.next != NO_NODE => head.next,
                b"the" | b"cast" if head.next != NO_NODE => {
                    let x = nodes.get(system, head.next)?.next;
                    if x == NO_NODE {
                        return Ok(());
                    }
                    x
                }
                _ => return Ok(()),
            };
        }
    }

    pub(crate) fn not_read_only_slice(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        place: u32,
        report: &mut Report,
    ) -> Result<(), Error> {
        let mut at = place;
        let mut depth = 0;
        while depth < 64 {
            depth += 1;
            let n = nodes.get(system, at)?;
            if n.kind != Kind::List || n.first == NO_NODE {
                return Ok(());
            }
            let head = nodes.get(system, n.first)?;
            let is_index = nodes.is(system, &head, b"index")?;
            if !is_index && !nodes.is(system, &head, b"field")? {
                return Ok(());
            }
            let e = head.next;
            if e == NO_NODE {
                return Ok(());
            }
            if is_index {
                let te = self.leases.type_at(system, e)?;
                let slice = self.slice_of(system, te)?;
                if slice != UNKNOWN {
                    let si = self.types.info(system, slice)?;
                    let element = self.types.info(system, si.element)?;
                    if si.mode != crate::types::info::WRITE && element.shape != Shape::Interior {
                        return self.type_error(
                            system,
                            nodes,
                            report,
                            b"L003",
                            place,
                            &[b"this changes an element of a read-only (slice T); take a (slice-mut T) to write"],
                        );
                    }
                    return Ok(());
                }
            }
            at = e;
        }
        Ok(())
    }

    pub(crate) fn note_frozen(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: u32,
        attrs: u32,
    ) -> Result<(), Error> {
        let scope = self.types.scope;
        if scope == 0 || attrs == NO_NODE {
            return Ok(());
        }
        let m = nodes.get(system, attrs)?;
        let mut mutable = false;
        if crate::shape::shape::is_map(&m) {
            let mut at = m.first;
            while at != NO_NODE {
                let k = nodes.get(system, at)?;
                if k.next == NO_NODE {
                    break;
                }
                let v = nodes.get(system, k.next)?;
                if nodes.is(system, &k, b":mut")? && nodes.is(system, &v, b"true")? {
                    mutable = true;
                }
                at = v.next;
            }
        }
        if mutable {
            return Ok(());
        }
        let n = nodes.get(system, name)?;
        let mut t = [0u8; NAME_BYTES];
        let l = text(system, nodes, &n, &mut t)?;
        let dl = self.directory_length;
        let directory = self.directory;
        match self
            .declarations
            .set_frozen(system, &directory[..dl], &t[..l], scope)
        {
            Ok(()) => Ok(()),
            Err(e) => Err(Error::Window(e)),
        }
    }

    fn object_named(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
        out: &mut [u8; NAME_BYTES],
    ) -> Result<usize, Error> {
        let n = nodes.get(system, at)?;
        if n.kind != Kind::List || n.first == NO_NODE || n.children != 2 {
            return Ok(0);
        }
        let head = nodes.get(system, n.first)?;
        let mut t = [0u8; NAME_BYTES];
        let hl = text(system, nodes, &head, &mut t)?;
        let h = &t[..hl];
        if h != b"borrow" && h != b"borrow-mut" && h != b"addr-of" {
            return Ok(0);
        }
        let p = nodes.get(system, head.next)?;
        if p.kind != Kind::Symbol {
            return Ok(0);
        }
        let n = text(system, nodes, &p, out)?;
        if n >= 2 && out[0] == b'c' && out[1] == b'/' {
            return Ok(0);
        }
        Ok(n)
    }

    fn one_object(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        first: u32,
        report: &mut Report,
    ) -> Result<(), Error> {
        if first == NO_NODE {
            return Ok(());
        }
        let second = nodes.get(system, first)?.next;
        if second == NO_NODE {
            return Ok(());
        }
        let mut a = [0u8; NAME_BYTES];
        let al = self.object_named(system, nodes, first, &mut a)?;
        let mut b = [0u8; NAME_BYTES];
        let bl = self.object_named(system, nodes, second, &mut b)?;
        if al == 0 || bl == 0 || a[..al] == b[..bl] {
            return Ok(());
        }
        self.type_error(
            system,
            nodes,
            report,
            b"E005",
            second,
            &[
                b"`",
                &a[..al],
                b"` and `",
                &b[..bl],
                b"` are different objects; only pointers into one object are ordered",
            ],
        )
    }

    fn operand(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        ty: Ty,
        family: &[u8],
        report: &mut Report,
    ) -> Result<(), Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL || ty == NEVER {
            return Ok(());
        }
        let info: Info = self.types.info(system, ty)?;
        let logical = family == b"and" || family == b"or" || family == b"xor" || family == b"not";
        if info.numeric() || (logical && info.shape == Shape::Bool) {
            return Ok(());
        }
        let ordered = family == b"lt" || family == b"le" || family == b"gt" || family == b"ge";
        if ordered && (info.shape == Shape::Ptr || info.shape == Shape::Lease) {
            return Ok(());
        }
        let elementwise =
            logical || family == b"add" || family == b"sub" || family == b"mul" || family == b"div";
        if elementwise && info.shape == Shape::Vector && info.element != UNKNOWN {
            let e = self.types.info(system, info.element)?;
            if e.numeric() {
                return Ok(());
            }
        }
        if elementwise && self.scalable_slice(system, ty)? {
            return Ok(());
        }
        let mut t = [0u8; 512];
        let n = self.types.text(system, ty, &mut t)?;
        self.type_error(
            system,
            nodes,
            report,
            b"E005",
            index,
            &[b"`", family, b"` needs numbers, not ", &t[..n]],
        )
    }

    fn operation(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        h: &[u8],
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let head = nodes.get(system, node.first)?;
        let f = family(h);
        match h {
            b"with-region" => return self.check_with_region(system, nodes, &head, report),
            b"region-alloc" => return self.check_region_alloc(system, nodes, &head, report),
            b"ghost" => return self.check_ghost(system, nodes, &head, report),
            b"old" | b"new" => return self.check_old_new(system, nodes, &head, h, report),
            b"with-provider" => return self.check_with_provider(system, nodes, &head, report),
            b"fail" => return self.check_fail(system, nodes, &head, report),
            b"handle" => return self.check_handle(system, nodes, &head, report),
            b"spawn" => return self.check_spawn(system, nodes, &head, report),
            b"let" => return self.binding(system, nodes, node, report),
            b"begin" | b"loop" => {
                let t = self.type_from(system, nodes, head.next, report)?;
                return Ok(if h == b"loop" { UNIT } else { t });
            }
            b"unsafe" => {
                let body = self.argument(system, nodes, node, 1)?;
                self.unsafe_depth += 1;
                let t = self.type_from(system, nodes, body, report);
                self.unsafe_depth -= 1;
                return t;
            }
            b"cap-alloc" => {
                if head.next == NO_NODE {
                    return Ok(UNKNOWN);
                }
                let t = self.read_type(system, nodes, head.next, report)?;
                let count = nodes.get(system, head.next)?.next;
                if count != NO_NODE {
                    let have = self.type_of(system, nodes, count, report)?;
                    self.expect(system, nodes, count, have, USIZE, report)?;
                }
                if t == UNKNOWN {
                    return Ok(UNKNOWN);
                }
                return self.types.owner(system, t);
            }
            b"cap-free" => {
                if head.next != NO_NODE {
                    let have = self.type_of(system, nodes, head.next, report)?;
                    if have != UNKNOWN
                        && (have == INTEGER
                            || have == DECIMAL
                            || self.types.info(system, have)?.shape != Shape::Own)
                    {
                        self.type_error(
                            system,
                            nodes,
                            report,
                            b"E005",
                            head.next,
                            &[b"cap-free takes an owner, as (cap-free (move x))"],
                        )?;
                    }
                }
                return Ok(UNIT);
            }
            b"copy-caps" => {
                self.type_from(system, nodes, head.next, report)?;
                return Ok(UNIT);
            }
            b"copy-bytes" => {
                let dest = head.next;
                if dest == NO_NODE {
                    return Ok(UNIT);
                }
                self.type_of(system, nodes, dest, report)?;
                let source = nodes.get(system, dest)?.next;
                if source == NO_NODE {
                    return Ok(UNIT);
                }
                let st = self.type_of(system, nodes, source, report)?;
                let count = nodes.get(system, source)?.next;
                self.type_from(system, nodes, count, report)?;
                let mut t = self.pointee(system, st)?;
                if t != UNKNOWN && self.types.info(system, t)?.shape == Shape::Slice {
                    t = self.types.info(system, t)?.element;
                }
                if t != UNKNOWN && self.unsafe_depth == 0 && self.types.info(system, t)?.caps {
                    let mut tt = [0u8; 512];
                    let tn = self.type_name(system, t, &mut tt)?;
                    self.type_error(system, nodes, report, b"L009", source, &[&tt[..tn], b" holds a capability or an owner, which copy-bytes would copy without its tag; use copy-caps"])?;
                }
                return Ok(UNIT);
            }
            b"the" => {
                let ty_index = head.next;
                if ty_index == NO_NODE {
                    return Ok(UNKNOWN);
                }
                let want = self.read_type(system, nodes, ty_index, report)?;
                let e = nodes.get(system, ty_index)?.next;
                if e != NO_NODE {
                    let have = self.type_of(system, nodes, e, report)?;
                    self.expect(system, nodes, e, have, want, report)?;
                }
                return Ok(want);
            }
            b"set!" => {
                let place = head.next;
                if place == NO_NODE {
                    return Ok(UNIT);
                }
                self.not_frozen(system, nodes, place, report)?;
                let want = self.type_of(system, nodes, place, report)?;
                self.not_loaded(system, nodes, place, report)?;
                self.not_read_only_slice(system, nodes, place, report)?;
                if self.ghost_depth > 0 && !self.is_ghost_place(system, nodes, place)? {
                    self.type_error(
                        system,
                        nodes,
                        report,
                        b"E005",
                        place,
                        &[b"ghost code cannot mutate runtime state"],
                    )?;
                }
                let value = nodes.get(system, place)?.next;
                if value != NO_NODE {
                    let have = self.type_of(system, nodes, value, report)?;
                    self.expect(system, nodes, value, have, want, report)?;
                    self.no_more(system, nodes, value, b"(set! place value)", report)?;
                }
                return Ok(UNIT);
            }
            b"if" => {
                let c = head.next;
                if c == NO_NODE {
                    return Ok(UNKNOWN);
                }
                let ct = self.type_of(system, nodes, c, report)?;
                self.expect(system, nodes, c, ct, BOOL, report)?;
                let then = nodes.get(system, c)?.next;
                if then == NO_NODE {
                    return Ok(UNIT);
                }
                let a = self.type_of(system, nodes, then, report)?;
                let other = nodes.get(system, then)?.next;
                if other == NO_NODE {
                    return Ok(UNIT);
                }
                let b = self.type_of(system, nodes, other, report)?;
                let rest = nodes_next(system, nodes, other)?;
                self.type_from(system, nodes, rest, report)?;
                let nil = self.types.nil;
                return Ok(if a == b {
                    a
                } else if a == NEVER || (a == nil && b != UNKNOWN) {
                    b
                } else if b == NEVER || (b == nil && a != UNKNOWN) {
                    a
                } else if a == INTEGER && b != UNKNOWN {
                    b
                } else if b == INTEGER && a != UNKNOWN {
                    a
                } else {
                    UNKNOWN
                });
            }
            b"make" => return self.make(system, nodes, &head, report),
            b"repeat" => return self.repeat(system, nodes, &head, report),
            b"tag" => return self.tag_form(system, nodes, &head, report),
            b"include-bytes" => {
                return self.include_bytes(system, nodes, node.first, &head, report);
            }
            b"?" => return self.question(system, nodes, &head, report),
            b"switch" => return self.switch_type(system, nodes, &head, report),
            b"some?" => {
                if head.next != NO_NODE {
                    let t = self.type_of(system, nodes, head.next, report)?;
                    self.option_element(system, nodes, head.next, t, b"some?", report)?;
                    let rest = nodes_next(system, nodes, head.next)?;
                    self.type_from(system, nodes, rest, report)?;
                }
                return Ok(BOOL);
            }
            b"if-some" => return self.if_some(system, nodes, &head, report),
            b"while" => {
                let c = head.next;
                if c != NO_NODE {
                    let ct = self.type_of(system, nodes, c, report)?;
                    self.expect(system, nodes, c, ct, BOOL, report)?;
                    let body = nodes.get(system, c)?.next;
                    self.type_from(system, nodes, body, report)?;
                }
                return Ok(UNIT);
            }
            b"return" => {
                if head.next != NO_NODE {
                    let have = self.type_of(system, nodes, head.next, report)?;
                    self.check_any_active_region_escape(
                        system,
                        nodes,
                        head.next,
                        have,
                        b"be returned out of (with-region ...)",
                        report,
                    )?;
                    let want = self.result;
                    self.expect(system, nodes, head.next, have, want, report)?;
                    self.no_more(system, nodes, head.next, b"(return [value])", report)?;
                }
                return Ok(NEVER);
            }
            b"go" => {
                if head.next == NO_NODE {
                    self.type_error(system, nodes, report, b"E002", node.first, &[b"(go label)"])?;
                    return Ok(NEVER);
                }
                let label = nodes.get(system, head.next)?;
                if label.kind != Kind::Symbol
                    || !self.label_in_scope(system, nodes, head.parent, &label)?
                {
                    let mut t = [0u8; NAME_BYTES];
                    let n = text(system, nodes, &label, &mut t)?;
                    self.type_error(
                        system,
                        nodes,
                        report,
                        b"E003",
                        head.next,
                        &[
                            b"`",
                            &t[..n],
                            b"` is not a label of a tagbody around this go",
                        ],
                    )?;
                }
                self.no_more(system, nodes, head.next, b"(go label)", report)?;
                return Ok(NEVER);
            }
            b"break" | b"continue" | b"unreachable" | b"trap" | b"fallthrough" => {
                if h == b"trap"
                    && self.current_contract.flags
                        & crate::analyze::declarations::CONTRACT_NEVER_PANICS
                        != 0
                    && self.unsafe_depth == 0
                    && self.ghost_depth == 0
                {
                    self.type_error(
                        system,
                        nodes,
                        report,
                        b"E005",
                        node.first,
                        &[b"function marked :never-panics cannot execute trap"],
                    )?;
                }
                self.type_from(system, nodes, head.next, report)?;
                return Ok(NEVER);
            }
            b"return-address" => {
                return self.types.pointer_to(system, U8);
            }
            b"go-indirect"
            | b"label-address"
            | b"offsetof"
            | b"reset!"
            | b"reset-vals!"
            | b"compare-and-set!"
            | b"compare-and-set-vals!"
            | b"swap!"
            | b"swap-vals!"
            | b"vreset!"
            | b"vswap!"
            | b"asm" => {
                return self.memory_type(system, nodes, node, h, report);
            }
            b"sizeof" | b"alignof" => {
                if head.next != NO_NODE {
                    self.read_type(system, nodes, head.next, report)?;
                }
                return Ok(USIZE);
            }
            b"feature-present?" => return Ok(BOOL),
            b"move" | b"copy" => {
                let t = self.type_from(system, nodes, head.next, report)?;
                if h == b"copy"
                    && t != UNKNOWN
                    && t != INTEGER
                    && t != DECIMAL
                    && self.types.info(system, t)?.shape == Shape::Own
                {
                    self.type_error(
                        system,
                        nodes,
                        report,
                        b"E005",
                        head.next,
                        &[b"an owner cannot be copied; hand it on with move"],
                    )?;
                }
                return Ok(t);
            }
            b"borrow" | b"borrow-mut" => {
                if head.next == NO_NODE {
                    return Ok(UNKNOWN);
                }
                self.atom_place = head.next;
                self.whole_place = head.next;
                let t = self.type_of(system, nodes, head.next, report)?;
                if t == UNKNOWN || t == INTEGER || t == DECIMAL || t == NEVER {
                    return Ok(UNKNOWN);
                }
                if self.no_label(system, nodes, head.next, t, report)?
                    || self.not_loaded(system, nodes, head.next, report)?
                {
                    return Ok(UNKNOWN);
                }
                if h == b"borrow-mut" {
                    self.not_frozen(system, nodes, head.next, report)?;
                    self.not_read_only_slice(system, nodes, head.next, report)?;
                }
                return self.types.lease(system, t, h == b"borrow-mut");
            }
            b"atomic-fence" | b"compiler-fence" => {
                let mut at = head.next;
                while at != NO_NODE {
                    let n = nodes.get(system, at)?;
                    if !shape::is_map(&n) {
                        let mut kw = [0u8; NAME_BYTES];
                        let is_kw = n.kind == Kind::Symbol
                            && text(system, nodes, &n, &mut kw)? > 1
                            && kw[0] == b':';
                        if !is_kw {
                            self.type_of(system, nodes, at, report)?;
                        }
                    }
                    at = n.next;
                }
                return Ok(UNIT);
            }
            b"forget" | b"drop" | b"drop-in-place" | b"vla-restore" | b"defer" | b"scope-exit"
            | b"va-start" | b"va-copy" | b"va-end" | b"mem-zero" | b"mem-move"
            | b"atomic-store" | b"fe-set-round" | b"fe-clear-except" | b"coro-resume"
            | b"coro-destroy" | b"coro-suspend" | b"co-return" | b"asm-block" | b"vec-store" => {
                self.type_from(system, nodes, head.next, report)?;
                return Ok(UNIT);
            }
            b"throw" | b"rethrow" | b"unwind-resume" | b"panic" | b"longjmp" => {
                if h == b"panic"
                    && self.current_contract.flags
                        & crate::analyze::declarations::CONTRACT_NEVER_PANICS
                        != 0
                    && self.unsafe_depth == 0
                    && self.ghost_depth == 0
                {
                    self.type_error(
                        system,
                        nodes,
                        report,
                        b"E005",
                        node.first,
                        &[b"function marked :never-panics cannot execute panic"],
                    )?;
                }
                self.type_from(system, nodes, head.next, report)?;
                return Ok(NEVER);
            }
            b"fe-get-round" | b"fe-test-except" => {
                self.type_from(system, nodes, head.next, report)?;
                return Ok(crate::types::types::U32);
            }
            b"setjmp" | b"mem-cmp" | b"spaceship" | b"fclassify" => {
                self.type_from(system, nodes, head.next, report)?;
                return Ok(crate::types::types::ISIZE);
            }
            b"noexcept-expr"
            | b"coro-done?"
            | b"atomic-is-lock-free?"
            | b"type-trait"
            | b"fcmp.ord"
            | b"fcmp.unord" => {
                self.type_from(system, nodes, head.next, report)?;
                return Ok(BOOL);
            }
            b"sizeof-val" | b"alignof-val" | b"ptr-diff" => {
                self.type_from(system, nodes, head.next, report)?;
                return Ok(USIZE);
            }
            b"pretty-function" => return Ok(crate::types::types::STR),
            b"slice-from-raw" => {
                if node.children == 3 && head.next != NO_NODE {
                    let p_ty = self.type_of(system, nodes, head.next, report)?;
                    let n_node = nodes.get(system, head.next)?.next;
                    if n_node != NO_NODE {
                        let _ = self.type_of(system, nodes, n_node, report)?;
                    }
                    if p_ty != UNKNOWN && p_ty != INTEGER && p_ty != DECIMAL && p_ty != NEVER {
                        let pi = self.types.info(system, p_ty)?;
                        if pi.element != UNKNOWN {
                            return self.types.slice_type(system, pi.element, true);
                        }
                    }
                    return Ok(UNKNOWN);
                }
                if head.next != NO_NODE {
                    let ty = self.read_type(system, nodes, head.next, report)?;
                    let rest = nodes.get(system, head.next)?.next;
                    self.type_from(system, nodes, rest, report)?;
                    return Ok(ty);
                }
                return Ok(UNKNOWN);
            }
            b"zero-init" | b"undef" | b"compound-lit" | b"vla-alloc" | b"va-arg" | b"cast.ptr"
            | b"cast.const" | b"cast.static" | b"cast.dynamic" | b"cast.reinterpret"
            | b"unsized-coerce" | b"base-cast" | b"alloca" | b"cap-alloc-aligned"
            | b"cap-realloc" => {
                if head.next != NO_NODE {
                    let ty = self.read_type(system, nodes, head.next, report)?;
                    let rest = nodes.get(system, head.next)?.next;
                    self.type_from(system, nodes, rest, report)?;
                    return Ok(ty);
                }
                return Ok(UNKNOWN);
            }
            b"borrow-rref" | b"forward" => {
                if head.next == NO_NODE {
                    return Ok(UNKNOWN);
                }
                self.whole_place = head.next;
                let t = self.type_of(system, nodes, head.next, report)?;
                if t == UNKNOWN || t == INTEGER || t == DECIMAL || t == NEVER {
                    return Ok(UNKNOWN);
                }
                return self.types.lease(system, t, true);
            }
            b"meta" => {
                let val = if head.next != NO_NODE {
                    nodes.get(system, head.next)?.next
                } else {
                    NO_NODE
                };
                return if val != NO_NODE {
                    self.type_of(system, nodes, val, report)
                } else {
                    Ok(UNKNOWN)
                };
            }
            b"atomic-load" => {
                if head.next == NO_NODE {
                    return Ok(UNKNOWN);
                }
                let pt = self.type_of(system, nodes, head.next, report)?;
                let rest = nodes.get(system, head.next)?.next;
                if rest != NO_NODE {
                    self.type_from(system, nodes, rest, report)?;
                }
                return self.pointee(system, pt);
            }
            b"fadd" | b"fsub" | b"fmul" | b"fdiv" | b"frem" | b"fma" | b"fsqrt" | b"fneg"
            | b"fabs" | b"fmin" | b"fmax" | b"ptr-offset" => {
                if head.next == NO_NODE {
                    return Ok(UNKNOWN);
                }
                let first = self.type_of(system, nodes, head.next, report)?;
                let rest = nodes.get(system, head.next)?.next;
                if rest != NO_NODE {
                    self.type_from(system, nodes, rest, report)?;
                }
                return Ok(first);
            }
            b"complex-make" => {
                let t = self.type_from(system, nodes, head.next, report)?;
                if t != UNKNOWN && self.types.info(system, t)?.shape == Shape::Float {
                    return self.types.complex(system, t);
                }
                return Ok(t);
            }
            b"complex-real" | b"complex-imag" | b"complex-abs" => {
                let t = self.type_from(system, nodes, head.next, report)?;
                if t != UNKNOWN {
                    let elem = self.types.info(system, t)?.element;
                    if elem != UNKNOWN {
                        return Ok(elem);
                    }
                }
                return Ok(t);
            }
            b"try" => {
                if head.next == NO_NODE {
                    return Ok(UNKNOWN);
                }
                let body_ty = self.type_of(system, nodes, head.next, report)?;
                let mut clause = nodes.get(system, head.next)?.next;
                while clause != NO_NODE {
                    let cn = nodes.get(system, clause)?;
                    if cn.kind == Kind::List && cn.first != NO_NODE {
                        let ch = nodes.get(system, cn.first)?;
                        let mut ct = [0u8; NAME_BYTES];
                        let cl = text(system, nodes, &ch, &mut ct)?;
                        if &ct[..cl] == b"catch" {
                            let spec = ch.next;
                            if spec != NO_NODE {
                                let sn = nodes.get(system, spec)?;
                                let mark = self.typed.mark();
                                let body_start = if crate::shape::shape::is_vector(&sn)
                                    && sn.first != NO_NODE
                                {
                                    let ename = sn.first;
                                    let etype = nodes.get(system, ename)?.next;
                                    let ety = if etype != NO_NODE {
                                        match self.types.parse(system, nodes, etype)? {
                                            Parsed::Type(t) => t,
                                            Parsed::Bad(_) => UNKNOWN,
                                        }
                                    } else {
                                        UNKNOWN
                                    };
                                    let en = nodes.get(system, ename)?;
                                    let mut eb = [0u8; NAME_BYTES];
                                    let el = text(system, nodes, &en, &mut eb)?;
                                    if el > 0 && &eb[..el] != b"_" {
                                        self.typed.bind_def(&eb[..el], ety, 0);
                                    }
                                    sn.next
                                } else {
                                    spec
                                };
                                if body_start != NO_NODE {
                                    let _ = self.type_from(system, nodes, body_start, report)?;
                                }
                                self.typed.leave(mark);
                            }
                        } else if &ct[..cl] == b"catch-all" || &ct[..cl] == b"finally" {
                            if ch.next != NO_NODE {
                                let _ = self.type_from(system, nodes, ch.next, report)?;
                            }
                        } else {
                            let _ = self.type_of(system, nodes, clause, report)?;
                        }
                    } else {
                        let _ = self.type_of(system, nodes, clause, report)?;
                    }
                    clause = cn.next;
                }
                return Ok(body_ty);
            }
            b"typeid" => {
                if head.next != NO_NODE {
                    let arg = nodes.get(system, head.next)?;
                    let is_local_or_val = if arg.kind == Kind::Symbol {
                        let mut ab = [0u8; NAME_BYTES];
                        let al = text(system, nodes, &arg, &mut ab)?;
                        self.typed.ty(&ab[..al]).is_some()
                            || self.locals.ty(&ab[..al]).is_some()
                            || self
                                .declarations
                                .value(system, &ab[..al])
                                .map_err(Error::Window)?
                                .is_some()
                    } else {
                        false
                    };
                    if !is_local_or_val
                        && let Parsed::Type(_) = self.types.parse(system, nodes, head.next)?
                    {
                        return self.types.pointer_to(system, U8);
                    }
                    let t = self.type_from(system, nodes, head.next, report)?;
                    if t != UNKNOWN && self.types.info(system, t)?.shape == Shape::Record {
                        return self.types.pointer_to(system, U8);
                    }
                    return Ok(t);
                }
                return self.types.pointer_to(system, U8);
            }
            b"pin-new" | b"pin-project" | b"placement-new" | b"const-eval" | b"let-pat"
            | b"let-static" | b"match" | b"if-let" | b"while-let" | b"for-iter"
            | b"if-consteval" | b"landing-pad" | b"catch-unwind" | b"coro-create"
            | b"co-await" | b"co-yield" | b"coro-promise" | b"async-block" | b"await"
            | b"gen-block" | b"yield" | b"lambda" | b"trait-call" | b"vcall" | b"member-access"
            | b"member-call" | b"fn-ref" | b"atomic-rmw" | b"add.overflow"
            | b"sub.overflow" | b"mul.overflow" | b"add.carry" | b"mul.wide" | b"neg.wrap"
            | b"neg.trap" | b"abs" | b"clz" | b"ctz" | b"popcnt" | b"bswap" | b"bitrev"
            | b"rotl" | b"rotr" | b"min" | b"max" | b"select" | b"complex-conj"
            | b"complex-add" | b"complex-sub" | b"complex-mul" | b"complex-div" | b"vec-load"
            | b"vec-splat" | b"vec-extract" | b"vec-insert" | b"vec-shuffle" | b"vec-mask"
            | b"vec-select" | b"vec-reduce" => {
                if let Ok(Some(v)) = self.declarations.value(system, h)
                    && v.function
                {
                    return self.call(system, nodes, node, h, report);
                }
                let t = self.type_from(system, nodes, head.next, report)?;
                return Ok(t);
            }
            b"field" => {
                let e = head.next;
                if e == NO_NODE {
                    return Ok(UNKNOWN);
                }
                self.whole_place = e;
                let base = self.type_of(system, nodes, e, report)?;
                let record = self.pointee(system, base)?;
                let name_index = nodes.get(system, e)?.next;
                if name_index != NO_NODE {
                    self.no_more(system, nodes, name_index, b"(field record name)", report)?;
                }
                if record == UNKNOWN || name_index == NO_NODE {
                    return Ok(UNKNOWN);
                }
                let info = self.types.info(system, record)?;
                if info.shape == Shape::Opaque {
                    let mut rt = [0u8; 512];
                    let rn = self.types.text(system, record, &mut rt)?;
                    self.type_error(
                        system,
                        nodes,
                        report,
                        b"E005",
                        name_index,
                        &[b"`", &rt[..rn], b"` is opaque: it has no fields"],
                    )?;
                    return Ok(UNKNOWN);
                }
                if info.shape != Shape::Record
                    && info.shape != Shape::Union
                    && info.shape != Shape::Tuple
                    && info.shape != Shape::Variant
                {
                    if record != INTEGER && record != DECIMAL {
                        let mut rt = [0u8; 512];
                        let rn = self.types.text(system, record, &mut rt)?;
                        self.type_error(
                            system,
                            nodes,
                            report,
                            b"E005",
                            e,
                            &[
                                b"`field` takes a record, union, tuple or variant; this is ",
                                &rt[..rn],
                            ],
                        )?;
                    }
                    return Ok(UNKNOWN);
                }
                let name_node = nodes.get(system, name_index)?;
                let mut t = [0u8; NAME_BYTES];
                let n = text(system, nodes, &name_node, &mut t)?;
                if let Some((_, f)) = self.types.select(system, record, &t[..n])? {
                    if f.ghost && self.ghost_depth == 0 && !self.in_contract {
                        self.type_error(
                            system,
                            nodes,
                            report,
                            b"E005",
                            name_index,
                            &[
                                b"ghost field `",
                                &t[..n],
                                b"` cannot be accessed in runtime code; use inside (ghost ...) or a contract",
                            ],
                        )?;
                    }
                    return Ok(f.ty);
                }
                let mut rt = [0u8; 512];
                let rn = self.types.text(system, record, &mut rt)?;
                let what: &[u8] = if info.shape == Shape::Tuple {
                    b"` has no element `"
                } else if info.shape == Shape::Variant {
                    b"` has no case field `"
                } else {
                    b"` has no field `"
                };
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    name_index,
                    &[b"`", &rt[..rn], what, &t[..n], b"`"],
                )?;
                return Ok(UNKNOWN);
            }
            b"count" | b"subslice" => return self.slice_form(system, nodes, node, h, report),
            b"bytes" => {
                let e = head.next;
                if e == NO_NODE || nodes.get(system, e)?.next != NO_NODE {
                    self.type_error(
                        system,
                        nodes,
                        report,
                        b"E002",
                        node.first,
                        &[b"(bytes s), s a str"],
                    )?;
                    self.type_from(system, nodes, e, report)?;
                    return Ok(UNKNOWN);
                }
                let t = self.type_of(system, nodes, e, report)?;
                if t != UNKNOWN && !self.types.is_str(system, t)? {
                    self.expect(system, nodes, e, t, STR, report)?;
                    return Ok(UNKNOWN);
                }
                return self.types.slice_type(system, U8, false);
            }
            b"index" => {
                let e = head.next;
                if e == NO_NODE {
                    return Ok(UNKNOWN);
                }
                self.whole_place = e;
                let base = self.type_of(system, nodes, e, report)?;
                let i = nodes.get(system, e)?.next;
                if i != NO_NODE {
                    self.no_more(system, nodes, i, b"(index array i)", report)?;
                    let it = self.type_of(system, nodes, i, report)?;
                    if it != UNKNOWN && it != INTEGER {
                        let info = self.types.info(system, it)?;
                        if !info.integral() {
                            self.type_error(
                                system,
                                nodes,
                                report,
                                b"E005",
                                i,
                                &[b"an index is an integer"],
                            )?;
                        }
                    }
                }
                let array = self.pointee(system, base)?;
                if array == UNKNOWN {
                    return Ok(UNKNOWN);
                }
                let info = self.types.info(system, array)?;
                if info.text {
                    self.type_error(
                        system,
                        nodes,
                        report,
                        b"E005",
                        e,
                        &[b"a str is not indexed by byte; index (bytes s), a (slice u8)"],
                    )?;
                    return Ok(UNKNOWN);
                }
                if array != base && self.types.info(system, base)?.shape == Shape::Ptr && info.sized
                {
                    return Ok(array);
                }
                return Ok(match info.shape {
                    Shape::Array | Shape::Slice | Shape::Vector => info.element,
                    _ => UNKNOWN,
                });
            }
            b"addr-of" => {
                self.atom_place = head.next;
                if head.next != NO_NODE {
                    self.not_frozen(system, nodes, head.next, report)?;
                }
                self.whole_place = head.next;
                let t = self.type_from(system, nodes, head.next, report)?;
                if t == UNKNOWN || t == INTEGER || t == DECIMAL {
                    return Ok(UNKNOWN);
                }
                if self.no_label(system, nodes, head.next, t, report)?
                    || self.not_loaded(system, nodes, head.next, report)?
                {
                    return Ok(UNKNOWN);
                }
                return self.types.pointer_to(system, t);
            }
            b"deref" => {
                self.atom_place = head.next;
                self.whole_place = head.next;
                let base = self.type_from(system, nodes, head.next, report)?;
                if let Some((_, t)) = self.wrapped(system, base)? {
                    return Ok(t);
                }
                let p = self.pointee(system, base)?;
                if p == base && base != UNKNOWN {
                    let sealed = self.types.info(system, base)?.shape == Shape::Sealed;
                    let what: &[u8] = if sealed {
                        b"a sealed capability cannot be dereferenced; unseal it with cap-unseal first"
                    } else {
                        b"`deref` needs a pointer here"
                    };
                    self.type_error(system, nodes, report, b"E005", head.next, &[what])?;
                }
                return Ok(if p == base { UNKNOWN } else { p });
            }
            _ => {}
        }
        if f == b"cast" {
            if head.next == NO_NODE {
                return Ok(UNKNOWN);
            }
            let mut want = self.read_type(system, nodes, head.next, report)?;
            if let Some((crate::types::info::VOLATILE, inner)) = self.wrapped(system, want)? {
                want = inner;
            }
            let e = nodes.get(system, head.next)?.next;
            if e != NO_NODE {
                let have = self.type_of(system, nodes, e, report)?;
                let rest = nodes.get(system, e)?.next;
                self.type_from(system, nodes, rest, report)?;
                if self.no_label(system, nodes, e, have, report)?
                    || self.no_label(system, nodes, head.next, want, report)?
                {
                    return Ok(UNKNOWN);
                }
                let hf = self.is_float(system, have)?;
                let wf = self.is_float(system, want)?;
                let what: &[u8] = if hf != wf
                    && (h == b"cast" || h == b"cast.trap")
                    && !self.is_integral(system, if hf { want } else { have })?
                {
                    b"`cast` converts between a float and an integer, not this type; its bits are cast.bits"
                } else if h == b"cast.trap" && wf {
                    b"`cast.trap` converts to an integer; to a float it is `cast`"
                } else {
                    b""
                };
                if !what.is_empty() {
                    self.type_error(system, nodes, report, b"E005", node.first, &[what])?;
                    return Ok(want);
                }
                self.rebuilt(system, nodes, e, have, want, report)?;
            }
            return Ok(want);
        }
        if one_of(f, &ARITHMETIC) || h == b"not" {
            let shift = f == b"shl" || f == b"shr" || f == b"sar";
            let mut count = 0;
            let mut ty = UNKNOWN;
            let mut first = true;
            let mut first_index = NO_NODE;
            let mut at = head.next;
            while at != NO_NODE {
                let t = self.type_of(system, nodes, at, report)?;
                self.operand(system, nodes, at, t, f, report)?;
                if first {
                    ty = t;
                    first_index = at;
                    first = false;
                } else if !shift
                    && !self.authority_from_first(system, ty, t)?
                    && !self.slices_alike(system, ty, t)?
                {
                    ty = self.unify(system, nodes, ty, first_index, t, at, report)?;
                }
                count += 1;
                at = nodes.get(system, at)?.next;
            }
            let want = if h == b"not" { 2 } else { 3 };
            if count == want
                && self.scalable_slice(system, ty)?
                && self.types.info(system, ty)?.mode != crate::types::info::WRITE
            {
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    first_index,
                    &[b"the destination of an operation over slices is written, so a (slice-mut T)"],
                )?;
            }
            if count != want && self.scalable_slice(system, ty)? {
                let what: &[u8] = if want == 2 {
                    b"over slices, `not` takes the destination slice, then one operand"
                } else {
                    b"over slices, an operation takes the destination slice, then two operands"
                };
                self.type_error(system, nodes, report, b"E002", node.first, &[what])?;
            }
            return Ok(ty);
        }
        if one_of(f, &COMPARE) {
            let mut ty = UNKNOWN;
            let mut known = UNKNOWN;
            let mut first = true;
            let mut first_index = NO_NODE;
            let mut at = head.next;
            while at != NO_NODE {
                let t = self.type_of(system, nodes, at, report)?;
                if known == UNKNOWN && t != INTEGER && t != DECIMAL {
                    known = t;
                }
                if f != b"eq" && f != b"ne" {
                    self.operand(system, nodes, at, t, f, report)?;
                }
                if first {
                    ty = t;
                    first_index = at;
                    first = false;
                } else {
                    ty = self.unify(system, nodes, ty, first_index, t, at, report)?;
                }
                at = nodes.get(system, at)?.next;
            }
            self.compare_keywords(system, nodes, head.next, known, report)?;
            if f == b"lt" || f == b"le" || f == b"gt" || f == b"ge" {
                self.one_object(system, nodes, head.next, report)?;
            }
            return Ok(BOOL);
        }
        self.type_from(system, nodes, head.next, report)?;
        Ok(UNKNOWN)
    }

    fn option_element(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
        t: Ty,
        form: &[u8],
        report: &mut Report,
    ) -> Result<Ty, Error> {
        if t == UNKNOWN || t == NEVER {
            return Ok(UNKNOWN);
        }
        if t != INTEGER && t != DECIMAL {
            let info = self.types.info(system, t)?;
            if info.shape == Shape::Option {
                return Ok(info.element);
            }
        }
        let mut tt = [0u8; 512];
        let tn = self.type_name(system, t, &mut tt)?;
        self.type_error(
            system,
            nodes,
            report,
            b"E005",
            at,
            &[b"`", form, b"` takes an option; this is ", &tt[..tn]],
        )?;
        Ok(UNKNOWN)
    }

    fn pointee(&mut self, system: &mut System, ty: Ty) -> Result<Ty, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL {
            return Ok(UNKNOWN);
        }
        let info = self.types.info(system, ty)?;
        match info.shape {
            Shape::Ptr | Shape::Own | Shape::Lease | Shape::Cap | Shape::Interior => {
                Ok(info.element)
            }
            _ => Ok(ty),
        }
    }

    pub(crate) fn read_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        match self.types.parse(system, nodes, index)? {
            Parsed::Type(t) => {
                self.type_permissions(system, nodes, index, report)?;
                Ok(t)
            }
            Parsed::Bad(mut f) => {
                let code = f.code;
                let at = f.node;
                self.error(system, nodes, report, code, at, &mut f.message)?;
                Ok(UNKNOWN)
            }
        }
    }

    fn rebuilt(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
        have: Ty,
        want: Ty,
        report: &mut Report,
    ) -> Result<(), Error> {
        if want == UNKNOWN || have == UNKNOWN || have == DECIMAL {
            return Ok(());
        }
        if !self.types.info(system, want)?.caps {
            return Ok(());
        }
        if have != INTEGER && self.types.info(system, have)?.caps {
            return Ok(());
        }
        let realisation = self.realisation.describe();
        self.type_error(system, nodes, report, b"E005", at, &[b"a capability cannot be rebuilt from an integer on ", realisation, b": an integer carries no authority; put an address on a capability with cap-with-address"])
    }

    fn repeat(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head: &Node,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let n_at = head.next;
        let x_at = nodes_next(system, nodes, n_at)?;
        if n_at == NO_NODE || x_at == NO_NODE || nodes_next(system, nodes, x_at)? != NO_NODE {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                head.parent,
                &[b"the form is (repeat n x)"],
            )?;
            return Ok(UNKNOWN);
        }
        let nt = self.type_of(system, nodes, n_at, report)?;
        let x = self.type_of(system, nodes, x_at, report)?;
        let n = match self.amount(system, nodes, n_at)? {
            Some(n) if n <= u32::MAX as u128 => n as u64,
            _ => {
                if nt != UNKNOWN {
                    self.type_error(
                        system,
                        nodes,
                        report,
                        b"E005",
                        n_at,
                        &[b"a repeat count is a constant: a number, a `def ^:const` or a sum or product of them"],
                    )?;
                }
                return Ok(UNKNOWN);
            }
        };
        if x == INTEGER || x == DECIMAL {
            self.type_error(
                system,
                nodes,
                report,
                b"E005",
                x_at,
                &[b"the element's type is not known; write it, as 0u8 or (the T x)"],
            )?;
            return Ok(UNKNOWN);
        }
        if x == UNKNOWN || x == NEVER {
            return Ok(UNKNOWN);
        }
        self.types.array_of(system, x, n)
    }

    fn result_region(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        result: Ty,
        params: &[Field],
        report: &mut Report,
    ) -> Result<(), Error> {
        if result == UNKNOWN || !self.types.holds_lease(system, result)? {
            return Ok(());
        }
        let mut wanted = [0u32; REGIONS];
        let (count, _) = self.types.lease_regions(system, result, &mut wanted)?;
        let mut leases = 0;
        let mut missing = NO_WORD;
        let static_word = self.types.word(system, b"static")?;
        let mut k = 0;
        while k < count {
            let w = wanted[k];
            let mut found = w == static_word;
            let mut i = 0;
            while i < params.len() {
                let ty = params[i].ty;
                if ty != UNKNOWN && self.types.holds_lease(system, ty)? {
                    if w & FROM != 0 {
                        found = found || params[i].name == w & !FROM;
                    } else {
                        let mut r = [0u32; REGIONS];
                        let (n, _) = self.types.lease_regions(system, ty, &mut r)?;
                        let mut j = 0;
                        while j < n {
                            found = found || r[j] == w;
                            j += 1;
                        }
                    }
                }
                i += 1;
            }
            if !found && missing == NO_WORD {
                missing = w;
            }
            k += 1;
        }
        let mut i = 0;
        while i < params.len() {
            let ty = params[i].ty;
            if ty != UNKNOWN && self.types.holds_lease(system, ty)? {
                leases += 1;
            }
            i += 1;
        }
        if count > 0 && missing == NO_WORD {
            return Ok(());
        }
        if count == 0 && leases == 1 {
            return Ok(());
        }
        let mut region = [0u8; NAME_BYTES];
        let n = if missing == NO_WORD {
            0
        } else {
            let f = Field::new(missing & !FROM, UNKNOWN);
            self.types.field_name(system, &f, &mut region)?
        };
        let from = missing != NO_WORD && missing & FROM != 0;
        let message: &[&[u8]] = if n > 0 && from {
            &[b"`:from ", &region[..n], b"` names no lease parameter"]
        } else if n > 0 {
            &[b"no parameter is a lease in region `", &region[..n], b"`"]
        } else if leases == 0 {
            &[b"a lease result needs a region: no parameter is a lease, so write :region or :from"]
        } else {
            &[b"several parameters are leases: write :from PARAM or :region on the result"]
        };
        self.type_error(system, nodes, report, b"L006", index, message)
    }

    pub(crate) fn scalable_slice(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL || ty == NEVER {
            return Ok(false);
        }
        let info: Info = self.types.info(system, ty)?;
        if info.shape != Shape::Slice || info.element == UNKNOWN {
            return Ok(false);
        }
        let v = self.types.info(system, info.element)?;
        if v.shape != Shape::Vector || v.sized || v.element == UNKNOWN {
            return Ok(false);
        }
        let e = self.types.info(system, v.element)?;
        Ok(e.numeric())
    }

    pub(crate) fn set_value(
        &mut self,
        system: &mut System,
        word: &[u8],
        value: &Value,
    ) -> Result<(), Error> {
        let directory = self.directory;
        match self
            .declarations
            .set_value(system, &directory[..self.directory_length], word, value)
        {
            Ok(()) => Ok(()),
            Err(e) => Err(Error::Window(e)),
        }
    }

    pub(crate) fn signature(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: u32,
        bind: bool,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let attrs = nodes.get(system, name)?.next;
        let params = nodes.get(system, attrs)?.next;
        let list = nodes.get(system, params)?;
        let mut count = 0;
        let mut at = list.first;
        let mut fields = [Field::new(crate::types::info::NO_WORD, UNKNOWN); 64];
        while at != NO_NODE {
            let pn = nodes.get(system, at)?;
            let mut t = [0u8; NAME_BYTES];
            let n = text(system, nodes, &pn, &mut t)?;
            let mut ty = self.read_type(system, nodes, pn.next, report)?;
            if self.no_label(system, nodes, pn.next, ty, report)?
                || self.passes_shared(system, nodes, pn.next, ty, report)?
            {
                ty = UNKNOWN;
            }
            let init = crate::analyze::passes::leases::initializes(system, nodes, at)?;
            let unread = crate::analyze::passes::leases::unread(system, nodes, at)?;
            if (init || unread)
                && ty != UNKNOWN
                && !crate::analyze::passes::leases::keyed_pointer(
                    system,
                    &mut self.types,
                    ty,
                    init,
                )?
            {
                let m: &[u8] = if init {
                    b"an {:initializes true} parameter is a pointer or write lease to a sized type, (ptr T) or (lease write T)"
                } else {
                    b"an {:unread true} parameter is a pointer or lease to a sized type, (ptr T) or (lease M T)"
                };
                self.type_error(system, nodes, report, b"E005", pn.next, &[m])?;
            }
            if count < 64 {
                fields[count] = Field::new(self.types.word(system, &t[..n])?, ty);
                if init {
                    fields[count].width = crate::analyze::passes::leases::INITIALIZES;
                }
                if unread {
                    fields[count].width |= crate::analyze::passes::leases::UNREAD;
                }
            } else if count == 64 {
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"R010",
                    at,
                    &[b"a function has at most 64 parameters"],
                )?;
            }
            count += 1;
            if bind {
                let def = self.fact_def(system, nodes, at, &t[..n], b"param")?;
                self.typed.bind_def(&t[..n], ty, def);
                self.leases.note(system, at, ty)?;
            }
            at = crate::shape::shape::next_field(system, nodes, at)?;
        }
        let n = if count > NAME_BYTES {
            NAME_BYTES
        } else {
            count
        };
        let form = nodes.get(system, name)?.parent;
        let extern_form = form != NO_NODE && {
            let first = nodes.get(system, form)?.first;
            let h = nodes.get(system, first)?;
            nodes.is(system, &h, b"extern")?
        };
        if extern_form {
            self.mark_writes(system, nodes, attrs, &mut fields[..n])?;
        }
        let mut result = self.read_type(system, nodes, list.next, report)?;
        if self.no_label(system, nodes, list.next, result, report)?
            || self.passes_shared(system, nodes, list.next, result, report)?
        {
            result = UNKNOWN;
        }
        self.result_region(
            system,
            nodes,
            list.next,
            result,
            &fields[..if count > NAME_BYTES {
                NAME_BYTES
            } else {
                count
            }],
            report,
        )?;
        let first = self.types.field_count();
        let mut i = 0;
        while i < count && i < 64 {
            self.types.add_field(system, &fields[i])?;
            i += 1;
        }
        let n = nodes.get(system, name)?;
        let mut t = [0u8; NAME_BYTES];
        let l = text(system, nodes, &n, &mut t)?;
        let mut flag = [0u8; NAME_BYTES];
        let variadic =
            match crate::shape::shape::attr_text(system, nodes, attrs, b":variadic", &mut flag)? {
                Some(4) => &flag[..4] == b"true",
                _ => false,
            };
        let value = Value {
            ty: result,
            params: if count > 64 { 64 } else { count as u32 },
            first,
            function: true,
            variadic,
            external: false,
        };
        self.set_value(system, &t[..l], &value)?;
        Ok(result)
    }

    fn slice_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        h: &[u8],
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let head = nodes.get(system, node.first)?;
        let e = head.next;
        let shape: &[u8] = if h == b"count" {
            b"(count s), s a slice or a lease or pointer to one"
        } else {
            b"(subslice s a) or (subslice s a b), s a slice or array or a lease or pointer to one"
        };
        let n = node.children;
        let ok = if h == b"count" {
            n == 2
        } else {
            n == 3 || n == 4
        };
        if !ok || e == NO_NODE {
            self.type_error(system, nodes, report, b"E002", node.first, &[shape])?;
            self.type_from(system, nodes, e, report)?;
            return Ok(UNKNOWN);
        }
        self.whole_place = e;
        let st = self.type_of(system, nodes, e, report)?;
        let mut slice = self.slice_of(system, st)?;
        if h == b"subslice" && slice != UNKNOWN && self.types.is_str(system, slice)? {
            self.type_error(
                system,
                nodes,
                report,
                b"E005",
                e,
                &[b"a str is not cut by byte; take (subslice (bytes s) a b), a (slice u8)"],
            )?;
            let after = nodes.get(system, e)?.next;
            self.type_from(system, nodes, after, report)?;
            return Ok(UNKNOWN);
        }
        if slice == UNKNOWN && h == b"subslice" {
            let a = self.array_of(system, st)?;
            if a != UNKNOWN {
                let element = self.types.info(system, a)?.element;
                let si = self.types.info(system, st)?;
                let write = si.shape == Shape::Lease && si.mode == crate::types::info::WRITE;
                slice = self.types.slice_type(system, element, write)?;
            }
        } else if slice != UNKNOWN && slice != st && h == b"subslice" {
            let si = self.types.info(system, st)?;
            let inner = self.types.info(system, slice)?;
            if inner.mode == crate::types::info::WRITE
                && !(si.shape == Shape::Lease && si.mode == crate::types::info::WRITE)
            {
                slice = self.types.slice_type(system, inner.element, false)?;
            }
        }
        if slice == UNKNOWN && st != UNKNOWN {
            let mut tt = [0u8; 512];
            let tn = self.type_name(system, st, &mut tt)?;
            self.type_error(
                system,
                nodes,
                report,
                b"E005",
                e,
                &[b"`", h, b"` takes a slice; this is ", &tt[..tn]],
            )?;
        }
        let mut at = nodes.get(system, e)?.next;
        while at != NO_NODE {
            let have = self.type_of(system, nodes, at, report)?;
            self.expect(system, nodes, at, have, USIZE, report)?;
            at = nodes.get(system, at)?.next;
        }
        if h == b"count" {
            return Ok(USIZE);
        }
        Ok(slice)
    }

    pub(crate) fn slice_of(&mut self, system: &mut System, ty: Ty) -> Result<Ty, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL || ty == NEVER {
            return Ok(UNKNOWN);
        }
        let info = self.types.info(system, ty)?;
        let s = match info.shape {
            Shape::Slice => ty,
            Shape::Ptr | Shape::Own | Shape::Lease if info.element != UNKNOWN => info.element,
            _ => return Ok(UNKNOWN),
        };
        if s != UNKNOWN && self.types.info(system, s)?.shape == Shape::Slice {
            return Ok(s);
        }
        Ok(UNKNOWN)
    }

    fn slices_alike(&mut self, system: &mut System, a: Ty, b: Ty) -> Result<bool, Error> {
        if a == UNKNOWN
            || b == UNKNOWN
            || a == INTEGER
            || b == INTEGER
            || a == DECIMAL
            || b == DECIMAL
        {
            return Ok(false);
        }
        let x = self.types.info(system, a)?;
        let y = self.types.info(system, b)?;
        if x.shape != Shape::Slice || y.shape != Shape::Slice {
            return Ok(false);
        }
        self.types.alike(system, x.element, y.element)
    }

    pub(crate) fn type_error(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
        code: &[u8],
        index: u32,
        parts: &[&[u8]],
    ) -> Result<(), Error> {
        let mut m = Message::new();
        let mut i = 0;
        while i < parts.len() {
            m.put(parts[i]);
            i += 1;
        }
        self.error(system, nodes, report, code, index, &mut m)
    }

    fn type_from(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let mut ty = UNIT;
        let mut at = index;
        while at != NO_NODE {
            ty = self.type_of(system, nodes, at, report)?;
            at = nodes.get(system, at)?.next;
        }
        Ok(ty)
    }

    fn type_name(
        &mut self,
        system: &mut System,
        ty: Ty,
        out: &mut [u8; 512],
    ) -> Result<usize, Error> {
        if ty == INTEGER {
            out[..17].copy_from_slice(b"an integer number");
            return Ok(17);
        }
        if ty == DECIMAL {
            out[..16].copy_from_slice(b"a decimal number");
            return Ok(16);
        }
        self.types.text(system, ty, out)
    }

    pub(crate) fn type_of(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let atom_place = self.atom_place == index;
        self.atom_place = NO_NODE;
        let whole_place = self.whole_place == index;
        self.whole_place = NO_NODE;
        if !self.deeper(system, nodes, index, report) {
            return Ok(UNKNOWN);
        }
        let r = self.type_of_node(system, nodes, index, report);
        self.depth -= 1;
        let mut ty = r?;
        if !atom_place && self.atom_misused(system, nodes, index, ty, report)? {
            ty = UNKNOWN;
        }
        if !whole_place && self.copied_whole(system, nodes, index, ty, report)? {
            ty = UNKNOWN;
        }
        self.leases.note(system, index, ty)?;
        if self.facts.is_some() && ty != INTEGER && ty != DECIMAL && ty != UNKNOWN {
            let mut t = [0u8; 512];
            let n = self.types.text(system, ty, &mut t)?.min(512);
            let node = nodes.get(system, index)?;
            if let Some(f) = self.facts.as_mut() {
                f.type_of(system, &node, &t[..n])?;
            }
        }
        Ok(ty)
    }

    fn type_of_node(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let node = nodes.get(system, index)?;
        match node.kind {
            Kind::Integer | Kind::Decimal => {
                return self.literal_type(system, nodes, index, report);
            }
            Kind::Boolean => return Ok(BOOL),
            Kind::Symbol => {
                let mut t = [0u8; NAME_BYTES];
                let n = text(system, nodes, &node, &mut t)?;
                let word = &t[..n];
                if let Some(ty) = self.typed.ty(word) {
                    if self.typed.is_ghost(word) && self.ghost_depth == 0 && !self.in_contract {
                        self.type_error(
                            system,
                            nodes,
                            report,
                            b"E005",
                            index,
                            &[
                                b"ghost binding `",
                                word,
                                b"` cannot be read in runtime code; use inside (ghost ...) or a contract",
                            ],
                        )?;
                    }
                    if self.facts.is_some() {
                        let def = self.typed.def(word).unwrap_or(0);
                        self.fact_ref(system, &node, word, b"local", def)?;
                    }
                    return Ok(ty);
                }
                if word == b"unit" {
                    return Ok(UNIT);
                }
                if word == b"nil" {
                    return Ok(self.types.nil);
                }
                return match self.declarations.value(system, word) {
                    Ok(Some(v)) if !v.function => {
                        self.fact_ref(system, &node, word, b"global", 0)?;
                        Ok(v.ty)
                    }
                    Ok(found) => match self.types.limit(word) {
                        Some((ty, _)) => Ok(ty),
                        None => {
                            let mut case = None;
                            if found.is_none() {
                                case = self.types.enum_case(system, word)?;
                                if case.is_none() {
                                    let mut dot = word.len();
                                    while dot > 0 && word[dot - 1] != b'.' {
                                        dot -= 1;
                                    }
                                    if dot > 1
                                        && self.resolve(system, 0, &word[..dot - 1], report)?
                                    {
                                        case = self.types.enum_case(system, word)?;
                                    }
                                }
                            }
                            if let Some((ty, value)) = case {
                                if value.is_none() {
                                    if self.find_member(system, nodes, index, word, true, report)? {
                                        return match self.declarations.value(system, word) {
                                            Ok(Some(v)) if !v.function => {
                                                self.fact_ref(system, &node, word, b"global", 0)?;
                                                Ok(v.ty)
                                            }
                                            Ok(_) => Ok(UNKNOWN),
                                            Err(e) => Err(Error::Window(e)),
                                        };
                                    }
                                    let mut dot = word.len();
                                    while word[dot - 1] != b'.' {
                                        dot -= 1;
                                    }
                                    let mut names = [0u8; 400];
                                    let nl = self.types.enum_case_names(system, ty, &mut names)?;
                                    self.type_error(
                                        system,
                                        nodes,
                                        report,
                                        b"E003",
                                        index,
                                        &[
                                            b"`",
                                            &word[..dot - 1],
                                            b"` has no case `",
                                            &word[dot..],
                                            b"`; its cases are ",
                                            &names[..nl],
                                        ],
                                    )?;
                                    return Ok(UNKNOWN);
                                }
                                return Ok(ty);
                            }
                            if found.is_none()
                                && self.find_member(system, nodes, index, word, true, report)?
                            {
                                return match self.declarations.value(system, word) {
                                    Ok(Some(v)) if !v.function => {
                                        self.fact_ref(system, &node, word, b"global", 0)?;
                                        Ok(v.ty)
                                    }
                                    Ok(_) => Ok(UNKNOWN),
                                    Err(e) => Err(Error::Window(e)),
                                };
                            }
                            if found.is_none()
                                && !word.is_empty()
                                && word[0] != b':'
                                && self.types.scope == 0
                                && !self.names_type_or_label(system, nodes, &node, word)?
                            {
                                self.type_error(
                                    system,
                                    nodes,
                                    report,
                                    b"E003",
                                    index,
                                    &[b"`", word, b"` is not a local, global, constant or function declared before this point"],
                                )?;
                            }
                            Ok(UNKNOWN)
                        }
                    },
                    Err(e) => Err(Error::Window(e)),
                };
            }
            Kind::Bytes => return self.types.bytes(system, node.text_length),
            Kind::Text => return Ok(STR),
            Kind::List => {}
            _ => return Ok(UNKNOWN),
        }
        if node.first == NO_NODE || node.quote != Quote::None {
            return Ok(UNKNOWN);
        }
        let head = nodes.get(system, node.first)?;
        if head.kind != Kind::Symbol {
            let ft = self.type_of(system, nodes, node.first, report)?;
            if ft != UNKNOWN
                && ft != INTEGER
                && ft != DECIMAL
                && self.types.info(system, ft)?.shape == Shape::Fn
            {
                return self.fn_value_call(system, nodes, &node, ft, report);
            }
            return Ok(UNKNOWN);
        }
        let mut t = [0u8; NAME_BYTES];
        let n = text(system, nodes, &head, &mut t)?;
        let h = &t[..n];
        if let Some(ft) = self.typed.ty(h)
            && ft != UNKNOWN
            && ft != INTEGER
            && ft != DECIMAL
            && self.types.info(system, ft)?.shape == Shape::Fn
        {
            return self.fn_value_call(system, nodes, &node, ft, report);
        }
        let generic = self.forms.expression(h) == Some(b"generic");
        if self.typed.ty(h).is_none() && generic {
            return match self.declarations.value(system, h) {
                Ok(Some(_)) => self.call(system, nodes, &node, h, report),
                Ok(None) => Ok(UNKNOWN),
                Err(e) => Err(Error::Window(e)),
            };
        }
        if self.typed.ty(h).is_none() && self.forms.expression(h).is_none() {
            if self.capabilities.find(h).is_some() {
                return self.capability_type(system, nodes, &node, h, report);
            }
            return self.call(system, nodes, &node, h, report);
        }
        let mut word = [0u8; NAME_BYTES];
        word[..n].copy_from_slice(h);
        self.operation(system, nodes, &node, &word[..n], report)
    }

    fn unify(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        a: Ty,
        a_index: u32,
        b: Ty,
        b_index: u32,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        if a == UNKNOWN || b == UNKNOWN {
            return Ok(UNKNOWN);
        }
        if a == b {
            return Ok(a);
        }
        let nil = self.types.nil;
        if a == INTEGER || a == DECIMAL || a == nil {
            if b != NEVER && b != INTEGER && b != DECIMAL {
                self.expect(system, nodes, a_index, a, b, report)?;
            }
            return Ok(b);
        }
        if b == INTEGER || b == DECIMAL || b == NEVER || a == NEVER || b == nil {
            self.expect(system, nodes, b_index, b, a, report)?;
            return Ok(if a == NEVER { b } else { a });
        }
        self.expect(system, nodes, b_index, b, a, report)?;
        Ok(UNKNOWN)
    }

    fn write_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        ty: Ty,
    ) -> Result<(), Error> {
        let mut t = [0u8; 512];
        let n = self.types.text(system, ty, &mut t)?;
        let mut name = nodes.get(system, index)?;
        let value_at = name.next;
        let mut value = nodes.get(system, value_at)?;
        let vector = value.parent;
        let mut list = Node::new(Kind::List, NO_NODE, 0, value.start);
        list.synthetic = true;
        let l = nodes.add(system, &list)?;
        let mut the = Node::new(Kind::Symbol, l, 0, value.start);
        the.synthetic = true;
        the.text = nodes.add_value(system, b"the")?;
        the.text_length = 3;
        nodes.add(system, &the)?;
        let mut tn = Node::new(Kind::Symbol, l, 0, value.start);
        tn.synthetic = true;
        tn.text = nodes.add_value(system, &t[..n])?;
        tn.text_length = n as u64;
        let ta = nodes.add(system, &tn)?;
        let mut tl = nodes.get(system, ta)?;
        tl.next = value_at;
        nodes.set(system, ta, &tl)?;
        let mut list = nodes.get(system, l)?;
        list.parent = vector;
        list.last = value_at;
        list.children = 3;
        list.next = value.next;
        nodes.set(system, l, &list)?;
        value.parent = l;
        value.next = NO_NODE;
        nodes.set(system, value_at, &value)?;
        name.next = l;
        nodes.set(system, index, &name)?;
        let mut v = nodes.get(system, vector)?;
        if v.last == value_at {
            v.last = l;
            nodes.set(system, vector, &v)?;
        }
        self.edited = true;
        Ok(())
    }
}

impl Check {
    pub(crate) fn fact_def(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        name: &[u8],
        kind: &[u8],
    ) -> Result<u64, Error> {
        let node = nodes.get(system, index)?;
        match self.facts.as_mut() {
            Some(f) if Facts::describes(&node) => {
                f.def(system, &node, name, kind)?;
                Ok(f.id(&node))
            }
            Some(_) => Ok(0),
            None => Ok(0),
        }
    }

    pub(crate) fn fact_ref(
        &mut self,
        system: &mut System,
        node: &Node,
        name: &[u8],
        kind: &[u8],
        def: u64,
    ) -> Result<(), Error> {
        match self.facts.as_mut() {
            Some(f) => f.reference(system, node, name, kind, def),
            None => Ok(()),
        }
    }
}

fn family(head: &[u8]) -> &[u8] {
    let mut i = 0;
    while i < head.len() {
        if head[i] == b'.' {
            return &head[..i];
        }
        i += 1;
    }
    head
}

fn nodes_next(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<u32, Error> {
    Ok(nodes.get(system, index)?.next)
}
