// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::export::adapt::Strategy;
use cap_common::export::lower;
use cap_common::export::nodes::origin;
use cap_common::export::place;
use cap_common::export::spelling::{keyword, spelled, spelling};
use cap_common::language::Language;
use cap_common::lisp::forms;
use cap_common::lisp::kind::Kind as Atom;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::shape;
use cap_common::system::system::System;
use cap_infer::text::{Name, Text};

use crate::typing::fault::Fault;
use crate::typing::source::{
    binding_name, child, first, get, head, is_head, is_map, is_mut_let, is_vector, lisp, literal,
    next, symbol,
};

use super::Export;
use super::forms::text_of;

impl Export {
    pub fn bindings(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        v: u32,
        top: bool,
    ) -> Result<(), Fault> {
        if !is_vector(system, nodes, v)? {
            return Err(self.uncovered(&[b"a binding that is not a vector"]));
        }
        let mut b = first(system, nodes, v)?;
        while b != NO_NODE {
            let e = next(system, nodes, b)?;
            let (name_at, mutable) = binding_name(system, nodes, b)?;
            let constant = !mutable;
            let name = match symbol(system, nodes, name_at)? {
                Some(s) => s,
                None => return Err(self.uncovered(&[b"a binding without a name"])),
            };
            if top && self.is_param(&name) && symbol(system, nodes, e)? == Some(name) {
                b = next(system, nodes, e)?;
                continue;
            }
            if (self.flat != NO_NODE && self.defer(system, nodes, b, &name, e)?)
                || self.take_bound(&name)
            {
                b = next(system, nodes, e)?;
                continue;
            }
            self.binding_mask = self.binding_const(system, nodes, b)?;
            let r = self.binding(system, nodes, &name, e, constant);
            self.binding_mask = 0;
            r?;
            b = next(system, nodes, e)?;
        }
        Ok(())
    }

    pub fn expression(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        self.deeper()?;
        let r = self.expression_node(system, nodes, index);
        self.depth -= 1;
        r
    }

    pub fn initializer(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        if is_head(system, nodes, index, b"repeat")? {
            let count = child(system, nodes, index, 1)?;
            let val = next(system, nodes, count)?;
            if self.is_zero_expr(system, nodes, val)? {
                return self.w(system, if self.cpp { b"{}" } else { b"{ 0 }" });
            }
            let n = match literal(system, nodes, count)? {
                Some(n) if n > 0 && n <= 256 => n,
                _ => return self.w(system, if self.cpp { b"{}" } else { b"{ 0 }" }),
            };
            self.w(system, b"{")?;
            let mut i: i128 = 0;
            while i < n {
                self.w(system, if i > 0 { b", " } else { b" " })?;
                self.initializer(system, nodes, val)?;
                i += 1;
            }
            return self.w(system, b" }");
        }
        if get(system, nodes, index)?.kind == Atom::Bytes {
            let n = get(system, nodes, index)?;
            self.w(system, b"{ ")?;
            let mut i = 0;
            while i < n.text_length {
                if i > 0 {
                    self.w(system, b", ")?;
                }
                let bv = nodes.value(system, &n, i).map_err(lisp)?;
                self.number(system, bv as i128)?;
                i += 1;
            }
            if n.text_length == 0 {
                self.w(system, b"0")?;
            }
            return self.w(system, b" }");
        }
        if !is_head(system, nodes, index, b"make")? {
            return self.expression(system, nodes, index);
        }
        let t = child(system, nodes, index, 1)?;
        let mut c = next(system, nodes, t)?;
        self.w(system, b"{")?;
        if c != NO_NODE && is_vector(system, nodes, c)? {
            let tag_node = first(system, nodes, c)?;
            let payload = if tag_node != NO_NODE {
                next(system, nodes, tag_node)?
            } else {
                NO_NODE
            };
            let is_opt = is_head(system, nodes, t, b"option")?;
            let is_res = is_head(system, nodes, t, b"result")?;
            if let Some(ts) = symbol(system, nodes, tag_node)? {
                let tw = ts.get();
                let kw = if !tw.is_empty() && tw[0] == b':' {
                    &tw[1..]
                } else {
                    tw
                };
                if is_opt {
                    if kw == b"None" || kw == b"none" {
                        self.w(system, b" .tag = 0 ")?;
                    } else {
                        self.w(system, b" .tag = 1")?;
                        if payload != NO_NODE {
                            self.w(system, b", .value = ")?;
                            if is_map(system, nodes, payload)? {
                                let pk = first(system, nodes, payload)?;
                                let pv = next(system, nodes, pk)?;
                                self.initializer(system, nodes, pv)?;
                            } else {
                                self.initializer(system, nodes, payload)?;
                            }
                            self.w(system, b" ")?;
                        }
                    }
                    return self.w(system, b"}");
                }
                if is_res {
                    let is_ok = kw == b"Ok" || kw == b"ok";
                    self.w(system, if is_ok { b" .tag = 1" } else { b" .tag = 0" })?;
                    if payload != NO_NODE {
                        self.w(
                            system,
                            if is_ok {
                                b", .u = { .ok = "
                            } else {
                                b", .u = { .err = "
                            },
                        )?;
                        if is_map(system, nodes, payload)? {
                            let pk = first(system, nodes, payload)?;
                            let pv = next(system, nodes, pk)?;
                            self.initializer(system, nodes, pv)?;
                        } else {
                            self.initializer(system, nodes, payload)?;
                        }
                        self.w(system, b" } ")?;
                    }
                    return self.w(system, b"}");
                }
                self.w(system, b" .tag = ")?;
                if let Some(vt) = symbol(system, nodes, t)? {
                    let vcn = self.cname(&vt)?;
                    self.w(system, vcn.get())?;
                    self.w(system, b"_")?;
                }
                if let Some(kn) = Name::from(kw) {
                    self.write_name(system, &kn)?;
                }
                if payload != NO_NODE && is_map(system, nodes, payload)? {
                    self.w(system, b", .data = { .")?;
                    if let Some(kn) = Name::from(kw) {
                        self.write_name(system, &kn)?;
                    }
                    self.w(system, b" = {")?;
                    let mut pk = first(system, nodes, payload)?;
                    let mut pi = 0;
                    while pk != NO_NODE {
                        let pv = next(system, nodes, pk)?;
                        self.w(system, if pi > 0 { b", ." } else { b" ." })?;
                        if let Some(fs) = symbol(system, nodes, pk)? {
                            let fw = fs.get();
                            let fraw = if !fw.is_empty() && fw[0] == b':' {
                                &fw[1..]
                            } else {
                                fw
                            };
                            if !fraw.is_empty() && fraw[0].is_ascii_digit() {
                                self.w(system, b"_")?;
                            }
                            if let Some(fnm) = Name::from(fraw) {
                                self.write_name(system, &fnm)?;
                            }
                        }
                        self.w(system, b" = ")?;
                        self.initializer(system, nodes, pv)?;
                        pi += 1;
                        pk = next(system, nodes, pv)?;
                    }
                    self.w(system, b" } }")?;
                }
                return self.w(system, b" }");
            }
        }
        if c != NO_NODE && is_map(system, nodes, c)? {
            let mut k = first(system, nodes, c)?;
            let mut i = 0;
            while k != NO_NODE {
                let v = next(system, nodes, k)?;
                self.w(system, if i > 0 { b", ." } else { b" ." })?;
                if let Some(s) = symbol(system, nodes, k)? {
                    let w = s.get();
                    let f = match Name::from(&w[1..]) {
                        Some(n) => n,
                        None => Name::new(),
                    };
                    self.write_name(system, &f)?;
                }
                self.w(system, b" = ")?;
                self.initializer(system, nodes, v)?;
                i += 1;
                k = next(system, nodes, v)?;
            }
            return self.w(system, b" }");
        }
        let mut i = 0;
        while c != NO_NODE {
            self.w(system, if i > 0 { b", " } else { b" " })?;
            self.initializer(system, nodes, c)?;
            i += 1;
            c = next(system, nodes, c)?;
        }
        self.w(system, b" }")
    }

    pub fn is_zero_expr(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        if index == NO_NODE {
            return Ok(false);
        }
        let n = get(system, nodes, index)?;
        match n.kind {
            Atom::Integer => return Ok(literal(system, nodes, index)? == Some(0)),
            Atom::Decimal => {
                let mut b = [0u8; 32];
                let k = text_of(system, nodes, index, &mut b)?;
                return Ok(&b[..k] == b"0.0" || &b[..k] == b"0");
            }
            Atom::Symbol => {
                if let Some(s) = symbol(system, nodes, index)? {
                    return Ok(s.is(b"nil") || s.is(b"false"));
                }
                return Ok(false);
            }
            Atom::List => {}
            _ => return Ok(false),
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(false),
        };
        match h.get() {
            b"the" | b"cast" => {
                let v = child(system, nodes, index, 2)?;
                self.is_zero_expr(system, nodes, v)
            }
            b"repeat" => {
                let v = child(system, nodes, index, 2)?;
                self.is_zero_expr(system, nodes, v)
            }
            b"complex-make" => {
                let re = child(system, nodes, index, 1)?;
                let im = next(system, nodes, re)?;
                Ok(
                    self.is_zero_expr(system, nodes, re)?
                        && self.is_zero_expr(system, nodes, im)?,
                )
            }
            b"make" => {
                let t = child(system, nodes, index, 1)?;
                let c = next(system, nodes, t)?;
                if c == NO_NODE {
                    return Ok(true);
                }
                if is_map(system, nodes, c)? {
                    let mut k = first(system, nodes, c)?;
                    while k != NO_NODE {
                        let v = next(system, nodes, k)?;
                        if !self.is_zero_expr(system, nodes, v)? {
                            return Ok(false);
                        }
                        k = next(system, nodes, v)?;
                    }
                    return Ok(true);
                }
                let mut cur = c;
                while cur != NO_NODE {
                    if !self.is_zero_expr(system, nodes, cur)? {
                        return Ok(false);
                    }
                    cur = next(system, nodes, cur)?;
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    pub fn items(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut c: u32,
        top: bool,
        returns: bool,
    ) -> Result<(), Fault> {
        let mut unwrap = top && self.in_generic_body();
        while c != NO_NODE {
            let after = next(system, nodes, c)?;
            if is_head(system, nodes, c, b"loc")? {
                c = after;
                continue;
            }
            if top && after == NO_NODE && returns && is_head(system, nodes, c, b"unreachable")? {
                return Ok(());
            }
            let mut rest = after;
            while rest != NO_NODE && is_head(system, nodes, rest, b"loc")? {
                rest = next(system, nodes, rest)?;
            }
            if unwrap && rest == NO_NODE && is_head(system, nodes, c, b"begin")? {
                unwrap = false;
                c = child(system, nodes, c, 1)?;
                continue;
            }
            unwrap = false;
            if is_head(system, nodes, c, b"unsafe")? {
                let body = self.unsafe_body(system, nodes, c)?;
                let tail = self.tail_value;
                self.tail_value = tail && rest == NO_NODE;
                let r = self.items(system, nodes, body, top, returns && rest == NO_NODE);
                self.tail_value = tail;
                r?;
                c = after;
                continue;
            }
            if self.cpp_item(system, nodes, c, rest, top, returns)? {
                c = after;
                continue;
            }
            let value = self.tail_value && rest == NO_NODE;
            if value && !is_mut_let(system, nodes, c)? {
                self.tail_value = false;
                let r = self.expression(system, nodes, c);
                self.tail_value = true;
                r?;
                self.w(system, b";\n")?;
                c = after;
                continue;
            }
            if is_mut_let(system, nodes, c)? {
                let saved = self.rename_count;
                let v = child(system, nodes, c, 1)?;
                self.flat = if top {
                    self.flat_body(system, nodes, c)?
                } else {
                    NO_NODE
                };
                let tail = self.tail_value;
                self.tail_value = false;
                let r = self.bindings(system, nodes, v, top);
                self.tail_value = tail && value;
                r?;
                let body = next(system, nodes, v)?;
                let r = self.items(system, nodes, body, top, returns && rest == NO_NODE);
                self.tail_value = tail;
                self.rename_count = saved;
                r?;
            } else {
                let tail = self.tail_value;
                self.tail_value = false;
                self.returning = returns && rest == NO_NODE;
                let r = self.statement(system, nodes, c);
                self.tail_value = tail;
                r?;
                self.w(system, b"\n")?;
            }
            c = after;
        }
        Ok(())
    }

    pub fn statement(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        self.deeper()?;
        let returning = self.returning;
        self.returning = false;
        let r = if returning && self.value_tail(system, nodes, index)? {
            Ok(())
        } else {
            self.statement_node(system, nodes, index, returning)
        };
        self.returning = false;
        self.depth -= 1;
        r
    }

    pub fn tagbody_items(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut c: u32,
    ) -> Result<(), Fault> {
        while c != NO_NODE {
            let after = next(system, nodes, c)?;
            if let Some(t) = symbol(system, nodes, c)? {
                self.write_name(system, &t)?;
                let mut n = after;
                while n != NO_NODE && is_head(system, nodes, n, b"loc")? {
                    n = next(system, nodes, n)?;
                }
                if n == NO_NODE || symbol(system, nodes, n)?.is_some() {
                    self.w(system, b": ;\n")?;
                } else {
                    self.w(system, b":\n")?;
                }
            } else if is_head(system, nodes, c, b"unsafe")? {
                let body = self.unsafe_body(system, nodes, c)?;
                self.tagbody_items(system, nodes, body)?;
            } else if !is_head(system, nodes, c, b"loc")?
                && !self.cpp_flat_let(system, nodes, c)?
                && !self.cpp_flat_binding(system, nodes, c)?
                && !self.deferred_declaration(system, nodes, c)?
                && !(is_head(system, nodes, c, b"begin")?
                    && self.cpp_item(system, nodes, c, NO_NODE, false, false)?)
            {
                self.statement(system, nodes, c)?;
                self.w(system, b"\n")?;
            }
            c = after;
        }
        Ok(())
    }

    pub fn unsafe_body(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Fault> {
        let a = child(system, nodes, index, 1)?;
        if a != NO_NODE && is_map(system, nodes, a)? {
            next(system, nodes, a)
        } else {
            Ok(a)
        }
    }

    fn address(&mut self, system: &mut System, nodes: &mut Nodes, a: u32) -> Result<(), Fault> {
        if !is_head(system, nodes, a, b"index")? {
            self.w(system, b"(")?;
            self.keyword(system, b"addr-of", b"")?;
            self.expression(system, nodes, a)?;
            return self.w(system, b")");
        }
        let p = child(system, nodes, a, 1)?;
        let i = next(system, nodes, p)?;
        if get(system, nodes, i)?.kind == Atom::Integer && literal(system, nodes, i)? == Some(0) {
            if let Some(s) = symbol(system, nodes, p)?
                && let Some(k) = self.string_of(&s)
            {
                let mut copy = [0u8; 4096];
                let len = if k.length > 4096 { 4096 } else { k.length };
                copy[..len].copy_from_slice(&self.arena[k.start..k.start + len]);
                self.w(system, b"\"")?;
                self.w(system, &copy[..len])?;
                return self.w(system, b"\"");
            }
            return self.expression(system, nodes, p);
        }
        if self.is_negation(system, nodes, i)? {
            let x = child(system, nodes, i, 2)?;
            self.w(system, b"(")?;
            self.expression(system, nodes, p)?;
            self.w(system, b" - ")?;
            let xt = if is_head(system, nodes, x, b"cast")? {
                child(system, nodes, x, 1)?
            } else {
                NO_NODE
            };
            if xt != NO_NODE && symbol(system, nodes, xt)? == Name::from(b"isize") {
                let e = child(system, nodes, x, 2)?;
                self.expression(system, nodes, e)?;
            } else {
                self.expression(system, nodes, x)?;
            }
            return self.w(system, b")");
        }
        self.w(system, b"(")?;
        self.keyword(system, b"addr-of", b"")?;
        self.expression(system, nodes, p)?;
        if is_head(system, nodes, i, b"the")? {
            let t = child(system, nodes, i, 1)?;
            let v = next(system, nodes, t)?;
            if symbol(system, nodes, t)? == Name::from(b"isize")
                && let Some(k) = literal(system, nodes, v)?
            {
                self.w(system, b"[(ptrdiff_t)")?;
                self.number(system, k)?;
                return self.w(system, b"])");
            }
        }
        self.w(system, b"[")?;
        self.expression(system, nodes, i)?;
        self.w(system, b"])")
    }

    fn arguments(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut c: u32,
    ) -> Result<(), Fault> {
        self.w(system, b"(")?;
        let mut i = 0;
        while c != NO_NODE {
            if i > 0 {
                self.w(system, b", ")?;
            }
            self.expression(system, nodes, c)?;
            i += 1;
            c = next(system, nodes, c)?;
        }
        self.w(system, b")")
    }

    fn array_set(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
    ) -> Result<u32, Fault> {
        self.flat_set(system, nodes, name, true)
    }

    fn array_type(&mut self, system: &mut System, nodes: &mut Nodes, e: u32) -> Result<u32, Fault> {
        let mut t = NO_NODE;
        if is_head(system, nodes, e, b"uninit")? {
            t = child(system, nodes, e, 1)?;
        } else if is_head(system, nodes, e, b"the")? {
            let v = child(system, nodes, e, 2)?;
            if is_head(system, nodes, v, b"uninit")? {
                t = child(system, nodes, e, 1)?;
            }
        }
        if t != NO_NODE && is_head(system, nodes, t, b"array")? {
            return Ok(t);
        }
        Ok(NO_NODE)
    }

    fn as_for(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        let mut items = [NO_NODE; 3];
        let mut n = 0;
        let mut c = child(system, nodes, index, 1)?;
        while c != NO_NODE {
            if !is_head(system, nodes, c, b"loc")? {
                if n == 2 {
                    return Ok(false);
                }
                items[n] = c;
                n += 1;
            }
            c = next(system, nodes, c)?;
        }
        let (init, lp) = if n == 1 && is_mut_let(system, nodes, items[0])? {
            let v = child(system, nodes, items[0], 1)?;
            let body = next(system, nodes, v)?;
            if body == NO_NODE || next(system, nodes, body)? != NO_NODE {
                return Ok(false);
            }
            let b0 = first(system, nodes, v)?;
            let e0 = if b0 == NO_NODE {
                NO_NODE
            } else {
                next(system, nodes, b0)?
            };
            if e0 == NO_NODE || next(system, nodes, e0)? != NO_NODE {
                return Ok(false);
            }
            (items[0], body)
        } else if n == 2 {
            (items[0], items[1])
        } else if n == 1 {
            (NO_NODE, items[0])
        } else {
            return Ok(false);
        };
        let (cond, body, step) = if is_head(system, nodes, lp, b"while")? {
            let cond = child(system, nodes, lp, 1)?;
            let body = next(system, nodes, cond)?;
            (cond, body, next(system, nodes, body)?)
        } else if is_head(system, nodes, lp, b"loop")? {
            let body = child(system, nodes, lp, 1)?;
            let step = next(system, nodes, body)?;
            if step != NO_NODE && is_head(system, nodes, step, b"if")? {
                return Ok(false);
            }
            (NO_NODE, body, step)
        } else {
            return Ok(false);
        };
        if !self.c_loop(system, nodes, body)? {
            return Ok(false);
        }
        if init != NO_NODE && is_mut_let(system, nodes, init)? {
            let v = child(system, nodes, init, 1)?;
            let b0 = first(system, nodes, v)?;
            let e = next(system, nodes, b0)?;
            let (name_at, _) = binding_name(system, nodes, b0)?;
            let name = match symbol(system, nodes, name_at)? {
                Some(s) => s,
                None => return Ok(false),
            };
            let saved = self.rename_count;
            self.other_keyword(system, b"while", b"for", b"", b" (")?;
            let captured = self.capture_start();
            let r = self.binding(system, nodes, &name, e, false);
            let range = self.capture_end(captured);
            r?;
            let mut copy = [0u8; 1024];
            let k = range.1 - range.0;
            if k < 2 || k > 1024 {
                return Err(Fault::new(b"R010", b"a `for` declaration too long"));
            }
            copy[..k].copy_from_slice(&self.arena[range.0..range.1]);
            self.arena_length = range.0;
            self.w(system, &copy[..k - 2])?;
            self.for_rest(system, nodes, cond, body, step)?;
            self.rename_count = saved;
            return Ok(true);
        }
        self.other_keyword(system, b"while", b"for", b"", b" (")?;
        if init != NO_NODE {
            self.expression(system, nodes, init)?;
        }
        self.for_rest(system, nodes, cond, body, step)?;
        Ok(true)
    }

    fn asm(&mut self, system: &mut System, nodes: &mut Nodes, index: u32) -> Result<(), Fault> {
        let mut c = child(system, nodes, index, 1)?;
        let mut volatile = false;
        let mut labels = NO_NODE;
        if is_map(system, nodes, c)? {
            let mut k = first(system, nodes, c)?;
            while k != NO_NODE {
                let v = next(system, nodes, k)?;
                if let Some(s) = symbol(system, nodes, k)? {
                    if s.is(b":volatile") {
                        volatile = true;
                    } else if s.is(b":goto") {
                        labels = v;
                    }
                }
                k = next(system, nodes, v)?;
            }
            c = next(system, nodes, c)?;
        }
        let operands = c;
        let text = next(system, nodes, operands)?;
        self.w(system, b"__asm__ ")?;
        if volatile {
            self.w(system, b"volatile ")?;
        }
        if labels != NO_NODE {
            self.w(system, b"goto ")?;
        }
        self.w(system, b"(")?;
        self.raw(system, nodes, text)?;
        let mut kind = 0;
        while kind < 3 {
            self.w(system, b" :")?;
            let want: &[u8] = match kind {
                0 => b"out",
                1 => b"in",
                _ => b"clobber",
            };
            let mut o = first(system, nodes, operands)?;
            let mut count = 0;
            while o != NO_NODE {
                if is_head(system, nodes, o, want)? {
                    self.w(system, if count > 0 { b", " } else { b" " })?;
                    count += 1;
                    let mut p = child(system, nodes, o, 1)?;
                    if let Some(s) = symbol(system, nodes, p)? {
                        self.w(system, b"[")?;
                        self.w(system, s.get())?;
                        self.w(system, b"] ")?;
                        p = next(system, nodes, p)?;
                    }
                    self.raw(system, nodes, p)?;
                    let e = next(system, nodes, p)?;
                    if e != NO_NODE {
                        self.w(system, b"(")?;
                        self.expression(system, nodes, e)?;
                        self.w(system, b")")?;
                    }
                }
                o = next(system, nodes, o)?;
            }
            kind += 1;
        }
        if labels != NO_NODE {
            self.w(system, b" :")?;
            let mut l = first(system, nodes, labels)?;
            let mut i = 0;
            while l != NO_NODE {
                self.w(system, if i > 0 { b", " } else { b" " })?;
                if let Some(s) = symbol(system, nodes, l)? {
                    self.write_name(system, &s)?;
                }
                i += 1;
                l = next(system, nodes, l)?;
            }
        }
        self.w(system, b");")
    }

    fn binding(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        e: u32,
        constant: bool,
    ) -> Result<(), Fault> {
        let mut c = self.cname(name)?;
        if self.mentions(system, nodes, e, name)? {
            self.counter += 1;
            let mut t = Text::new();
            t.put(c.get());
            t.put(b"_");
            t.number(self.counter as i64);
            c = match Name::from(t.get()) {
                Some(n) => n,
                None => return Err(Fault::new(b"R010", b"a name too long")),
            };
        }
        let mut d = Text::new();
        d.put(c.get());
        let mut typed = NO_NODE;
        let mut value = e;
        if is_head(system, nodes, e, b"the")? {
            typed = child(system, nodes, e, 1)?;
            value = next(system, nodes, typed)?;
            if is_head(system, nodes, typed, b"volatile")?
                && self.volatile_count < self.volatiles.len()
            {
                self.volatiles[self.volatile_count] = *name;
                self.volatile_count += 1;
            }
        }
        if self.cpp && is_head(system, nodes, value, b"make")? {
            let c = child(system, nodes, value, 1)?;
            if let Some(n) = symbol(system, nodes, c)?
                && n.get().starts_with(crate::cpp::lambdas::LAMBDA)
            {
                typed = NO_NODE;
            }
        }
        if is_head(system, nodes, value, b"vla-alloc")? {
            let elem_ty = child(system, nodes, value, 1)?;
            if is_head(system, nodes, elem_ty, b"vla")? {
                self.declare(system, nodes, elem_ty, &d)?;
                self.w(system, b";\n")?;
            } else {
                let len_expr = next(system, nodes, elem_ty)?;
                let mut vd = Text::new();
                vd.put(c.get());
                vd.put(b"[");
                if len_expr != NO_NODE {
                    let saved = self.capture_start();
                    let r = self.expression(system, nodes, len_expr);
                    let range = self.capture_end(saved);
                    r?;
                    vd.put(&self.arena[range.0..range.1]);
                    self.arena_length = range.0;
                }
                vd.put(b"]");
                self.declare(system, nodes, elem_ty, &vd)?;
                self.w(system, b";\n")?;
            }
        } else if is_head(system, nodes, value, b"uninit")? {
            if typed == NO_NODE {
                typed = child(system, nodes, value, 1)?;
            }
            self.pending = self.binding_mask & !1;
            let r = self.declare(system, nodes, typed, &d);
            self.pending = 0;
            r?;
            self.w(system, b";\n")?;
        } else if typed != NO_NODE || self.is_layout_cast(system, nodes, value)? {
            if typed == NO_NODE {
                typed = child(system, nodes, value, 1)?;
            }
            if constant {
                self.w(system, b"const ")?;
            }
            self.pending = self.binding_mask;
            let r = self.declare(system, nodes, typed, &d);
            self.pending = 0;
            r?;
            self.w(system, b" = ")?;
            self.initializer(system, nodes, value)?;
            self.w(system, b";\n")?;
        } else {
            self.w(
                system,
                match (constant || self.binding_mask & 1 != 0, self.cpp) {
                    (true, false) => b"const __auto_type ",
                    (false, false) => b"__auto_type ",
                    (true, true) => b"const auto ",
                    (false, true) => b"auto ",
                },
            )?;
            self.w(system, c.get())?;
            self.w(system, b" = ")?;
            self.expression(system, nodes, value)?;
            self.w(system, b";\n")?;
        }
        if c != *name && self.rename_count < 256 {
            self.renames[self.rename_count] = (*name, c);
            self.rename_count += 1;
        }
        Ok(())
    }

    fn bound_name(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        c: u32,
        hidden: &Name,
    ) -> Result<Option<Name>, Fault> {
        if !is_head(system, nodes, c, b"set!")? {
            return Ok(None);
        }
        let x = child(system, nodes, c, 1)?;
        let mut v = next(system, nodes, x)?;
        if is_head(system, nodes, v, b"borrow-mut")? || is_head(system, nodes, v, b"borrow")? {
            v = child(system, nodes, v, 1)?;
        } else {
            return Ok(None);
        }
        if !(is_head(system, nodes, v, b"field")? || is_head(system, nodes, v, b"index")?) {
            return Ok(None);
        }
        let mut base = child(system, nodes, v, 1)?;
        if is_head(system, nodes, base, b"deref")? {
            base = child(system, nodes, base, 1)?;
        }
        if symbol(system, nodes, base)? != Some(*hidden) {
            return Ok(None);
        }
        symbol(system, nodes, x)
    }

    fn break_out(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        if self.rust_exit == 0 {
            self.exits += 1;
            self.rust_exit = self.exits;
        }
        self.note(system, nodes, index, Language::Rust, b"break")?;
        self.keyword(system, b"go", b" ")?;
        self.exit_label(system, self.rust_exit)?;
        self.w(system, b";")
    }

    fn c_base_cast(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        ty: u32,
        expr: u32,
    ) -> Result<(), Fault> {
        let base_node = if is_head(system, nodes, ty, b"ptr")? {
            child(system, nodes, ty, 1)?
        } else {
            ty
        };
        self.write_walker_origin(system, b"base-cast")?;
        if let Some(bs) = symbol(system, nodes, base_node)? {
            let bc = self.cname(&bs)?;
            self.w(system, b"(&((")?;
            self.expression(system, nodes, expr)?;
            self.w(system, b")->__base_")?;
            self.w(system, bc.get())?;
            return self.w(system, b"))");
        }
        self.w(system, b"((")?;
        let empty = Text::new();
        self.declare(system, nodes, ty, &empty)?;
        self.w(system, b")(")?;
        self.expression(system, nodes, expr)?;
        self.w(system, b"))")
    }

    fn c_lambda_expression(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        a: u32,
    ) -> Result<(), Fault> {
        let mut cur = a;
        if cur != NO_NODE && is_map(system, nodes, cur)? {
            cur = next(system, nodes, cur)?;
        }
        let mut params = cur;
        let second = if cur != NO_NODE {
            next(system, nodes, cur)?
        } else {
            NO_NODE
        };
        if second != NO_NODE && is_vector(system, nodes, second)? {
            params = second;
        }
        let ret = if params != NO_NODE {
            next(system, nodes, params)?
        } else {
            NO_NODE
        };
        self.counter += 1;
        let mut cl_name = Text::new();
        cl_name.put(b"__cap_closure_");
        cl_name.number(self.counter as i64);
        let mut ret_text = Text::new();
        if ret != NO_NODE && symbol(system, nodes, ret)? != Name::from(b"_") {
            let saved = self.capture_start();
            let empty = Text::new();
            let r = self.declare(system, nodes, ret, &empty);
            let range = self.capture_end(saved);
            r?;
            ret_text.put(&self.arena[range.0..range.1]);
            self.arena_length = range.0;
        } else {
            ret_text.put(b"int");
        }
        let mut param_text = Text::new();
        if params != NO_NODE && is_vector(system, nodes, params)? {
            let p0 = first(system, nodes, params)?;
            self.parameter_list(system, nodes, p0, &mut param_text)?;
        }
        self.write_walker_origin(system, b"lambda")?;
        self.w(system, b"({\n")?;
        self.emit_c_lambda_adapter(system, cl_name.get(), ret_text.get(), param_text.get())?;
        self.w(system, cl_name.get())?;
        self.w(system, b" __cl = { 0, 0 };\n__cl;\n})")
    }

    fn c_loop(&mut self, system: &mut System, nodes: &mut Nodes, body: u32) -> Result<bool, Fault> {
        if body == NO_NODE || self.in_generic_body() {
            return Ok(true);
        }
        let mut inner = body;
        while is_head(system, nodes, inner, b"unsafe")? {
            let u = self.unsafe_body(system, nodes, inner)?;
            if u == NO_NODE || next(system, nodes, u)? != NO_NODE {
                return Ok(false);
            }
            inner = u;
        }
        if !is_head(system, nodes, inner, b"begin")? && !is_head(system, nodes, inner, b"tagbody")?
        {
            return Ok(false);
        }
        let step = next(system, nodes, body)?;
        if step != NO_NODE
            && is_head(system, nodes, step, b"if")?
            && self.do_test(system, nodes, step)?.is_none()
        {
            return Ok(false);
        }
        Ok(step == NO_NODE || next(system, nodes, step)? == NO_NODE)
    }

    fn c_match_statement(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        scrut: u32,
        arms: u32,
        returning: bool,
    ) -> Result<(), Fault> {
        self.write_walker_origin(system, b"match")?;
        self.w(system, b"switch ((")?;
        self.expression(system, nodes, scrut)?;
        self.w(system, b").tag) {\n")?;
        let mut arm = arms;
        while arm != NO_NODE {
            let pat = first(system, nodes, arm)?;
            let body = if pat != NO_NODE {
                next(system, nodes, pat)?
            } else {
                NO_NODE
            };
            if pat != NO_NODE {
                let is_wild = match symbol(system, nodes, pat)? {
                    Some(s) => s.is(b"_"),
                    None => false,
                };
                if is_wild {
                    self.w(system, b"default:\n")?;
                } else {
                    self.w(system, b"case ")?;
                    if is_vector(system, nodes, pat)? {
                        let tag_sym = first(system, nodes, pat)?;
                        if let Some(ts) = symbol(system, nodes, tag_sym)? {
                            let tw = ts.get();
                            let start = if !tw.is_empty() && tw[0] == b':' {
                                1
                            } else {
                                0
                            };
                            self.w(system, &tw[start..])?;
                        }
                    } else if let Some(ps) = symbol(system, nodes, pat)? {
                        let pw = ps.get();
                        let start = if !pw.is_empty() && pw[0] == b':' {
                            1
                        } else {
                            0
                        };
                        self.w(system, &pw[start..])?;
                    } else {
                        self.expression(system, nodes, pat)?;
                    }
                    self.w(system, b":\n")?;
                }
                if body != NO_NODE {
                    self.returning = returning;
                    self.statement(system, nodes, body)?;
                    self.w(system, b"\n")?;
                }
                if !returning {
                    self.w(system, b"break;\n")?;
                }
            }
            arm = next(system, nodes, arm)?;
        }
        self.w(system, b"}")
    }

    fn c_vcall(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        obj: u32,
        slot: u32,
    ) -> Result<(), Fault> {
        self.write_walker_origin(system, b"vcall")?;
        self.w(system, b"((")?;
        self.expression(system, nodes, obj)?;
        self.w(system, b")->__vptr->")?;
        if let Some(s) = symbol(system, nodes, slot)? {
            self.write_name(system, &s)?;
        } else {
            self.expression(system, nodes, slot)?;
        }
        self.w(system, b"((")?;
        self.expression(system, nodes, obj)?;
        self.w(system, b")")?;
        let mut arg = next(system, nodes, slot)?;
        while arg != NO_NODE {
            self.w(system, b", ")?;
            self.expression(system, nodes, arg)?;
            arg = next(system, nodes, arg)?;
        }
        self.w(system, b"))")
    }

    fn clause(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        c: u32,
        returning: bool,
    ) -> Result<(), Fault> {
        let mut s = child(system, nodes, c, 1)?;
        if is_head(system, nodes, c, b"case")? {
            self.keyword(system, b"case", b" ")?;
            self.expression(system, nodes, s)?;
            self.w(system, b":\n")?;
            s = next(system, nodes, s)?;
        } else if is_head(system, nodes, c, b"default")? {
            self.keyword(system, b"default", b":\n")?;
        } else {
            return Err(self.uncovered(&[b"a switch clause that is not `case` or `default`"]));
        }
        let mut last = NO_NODE;
        let mut k = s;
        while k != NO_NODE {
            if !is_head(system, nodes, k, b"loc")? {
                last = k;
            }
            k = next(system, nodes, k)?;
        }
        let saved = self.rename_count;
        let r = self.items(system, nodes, s, false, returning);
        self.rename_count = saved;
        r?;
        let ends = last != NO_NODE
            && (is_head(system, nodes, last, b"fallthrough")?
                || is_head(system, nodes, last, b"return")?
                || is_head(system, nodes, last, b"go")?
                || is_head(system, nodes, last, b"break")?
                || is_head(system, nodes, last, b"continue")?
                || (returning && self.returns_value(system, nodes, last)?));
        if !ends {
            self.w(system, b"break;\n")?;
        }
        Ok(())
    }

    fn compound_initializer(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        c: u32,
    ) -> Result<(), Fault> {
        self.w(system, b"{")?;
        if c != NO_NODE && is_map(system, nodes, c)? {
            let mut k = first(system, nodes, c)?;
            let mut i = 0;
            while k != NO_NODE {
                let v = next(system, nodes, k)?;
                self.w(system, if i > 0 { b", ." } else { b" ." })?;
                if let Some(s) = symbol(system, nodes, k)? {
                    let w = s.get();
                    let start = if !w.is_empty() && w[0] == b':' { 1 } else { 0 };
                    if let Some(f) = Name::from(&w[start..]) {
                        self.write_name(system, &f)?;
                    }
                }
                self.w(system, b" = ")?;
                self.initializer(system, nodes, v)?;
                i += 1;
                k = next(system, nodes, v)?;
            }
            return self.w(system, b" }");
        }
        let mut cur = if c != NO_NODE && is_vector(system, nodes, c)? {
            first(system, nodes, c)?
        } else {
            c
        };
        let mut i = 0;
        while cur != NO_NODE {
            self.w(system, if i > 0 { b", " } else { b" " })?;
            self.initializer(system, nodes, cur)?;
            i += 1;
            cur = next(system, nodes, cur)?;
        }
        self.w(system, b" }")
    }

    fn conditional(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        c: u32,
        a: u32,
    ) -> Result<(), Fault> {
        let b = next(system, nodes, a)?;
        if b == NO_NODE {
            self.w(system, b"({ if (")?;
            self.expression(system, nodes, c)?;
            self.w(system, b") { ")?;
            self.statement(system, nodes, a)?;
            return self.w(system, b" } 0; })");
        }
        if self.is_value(system, nodes, a, 1)? && self.is_value(system, nodes, b, 0)? {
            return self.expression(system, nodes, c);
        }
        if self.is_boolean(system, nodes, b, false)? {
            self.w(system, b"(")?;
            self.expression(system, nodes, c)?;
            self.w(system, b" && ")?;
            self.expression(system, nodes, a)?;
            return self.w(system, b")");
        }
        if self.is_boolean(system, nodes, a, true)? {
            self.w(system, b"(")?;
            self.expression(system, nodes, c)?;
            self.w(system, b" || ")?;
            self.expression(system, nodes, b)?;
            return self.w(system, b")");
        }
        self.w(system, b"(")?;
        self.expression(system, nodes, c)?;
        self.w(system, b" ? ")?;
        self.expression(system, nodes, a)?;
        self.w(system, b" : ")?;
        self.expression(system, nodes, b)?;
        self.w(system, b")")
    }

    fn cpp_flat_binding(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        c: u32,
    ) -> Result<bool, Fault> {
        if !self.cpp || !is_head(system, nodes, c, b"set!")? {
            return Ok(false);
        }
        let x = child(system, nodes, c, 1)?;
        let name = match symbol(system, nodes, x)? {
            Some(n) => n,
            None => return Ok(false),
        };
        if self.take_bound(&name) {
            return Ok(true);
        }
        let mut f = 0;
        while f < self.flat_binding_count && self.flat_bindings[f] != name {
            f += 1;
        }
        if f == self.flat_binding_count {
            return Ok(false);
        }
        let mut at = 0;
        while at < self.deferred_count && self.deferred[at].0 != name {
            at += 1;
        }
        if at == self.deferred_count {
            return Ok(false);
        }
        let mut names = [Name::new(); 8];
        let mut count = 0;
        let mut n = next(system, nodes, c)?;
        while n != NO_NODE && count < 8 {
            if is_head(system, nodes, n, b"loc")? {
                n = next(system, nodes, n)?;
                continue;
            }
            let (b, inner) = self.cpp_flat_bound(system, nodes, n, &name)?;
            if let Some(b) = b {
                names[count] = b;
                count += 1;
                n = inner;
                continue;
            }
            match self.bound_name(system, nodes, n, &name)? {
                Some(b) => {
                    names[count] = b;
                    count += 1;
                }
                None => break,
            }
            n = next(system, nodes, n)?;
        }
        if count == 0 {
            return Ok(false);
        }
        let mut i = 0;
        while i < at {
            let (b, e) = self.deferred[i];
            self.deferred_binding(system, nodes, i, &b, e)?;
            i += 1;
        }
        let e = self.deferred[at].1;
        let mut t = e;
        if is_head(system, nodes, t, b"the")? {
            t = child(system, nodes, t, 1)?;
        }
        let reference = is_head(system, nodes, t, b"lease")?;
        let mut value = next(system, nodes, x)?;
        if reference
            && (is_head(system, nodes, value, b"borrow-mut")?
                || is_head(system, nodes, value, b"borrow")?)
        {
            value = child(system, nodes, value, 1)?;
        }
        self.w(system, if reference { b"auto &[" } else { b"auto [" })?;
        i = 0;
        while i < count {
            if i > 0 {
                self.w(system, b", ")?;
            }
            let cn = self.cname(&names[i])?;
            self.w(system, cn.get())?;
            self.cpp_lease(names[i]);
            self.bound_names[i] = names[i];
            i += 1;
        }
        self.bound_count = count;
        self.w(system, b"] = ")?;
        self.expression(system, nodes, value)?;
        self.w(system, b";\n")?;
        let mut end = at + 1;
        while end < self.deferred_count {
            let (b, e) = self.deferred[end];
            let mut named = false;
            i = 0;
            while i < count {
                named |= names[i] == b;
                i += 1;
            }
            if self.waits_flat(&b)
                || (self.array_type(system, nodes, e)? != NO_NODE
                    && self.array_set(system, nodes, &b)? != NO_NODE)
            {
                break;
            }
            if !named {
                self.deferred_binding(system, nodes, end, &b, e)?;
            }
            end += 1;
        }
        let mut k = 0;
        while end + k < self.deferred_count {
            self.deferred[k] = self.deferred[end + k];
            self.deferred_masks[k] = self.deferred_masks[end + k];
            k += 1;
        }
        self.deferred_count = k;
        Ok(true)
    }

    fn defer(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        b: u32,
        name: &Name,
        e: u32,
    ) -> Result<bool, Fault> {
        if self.deferred_count == 64 {
            return Ok(false);
        }
        let binding = self.cpp
            && self.flat_binding_count < 8
            && crate::export::cpp::made_binding_key(system, nodes, b)?
            && self.flat_set(system, nodes, name, false)? != NO_NODE;
        if binding {
            self.flat_bindings[self.flat_binding_count] = *name;
            self.flat_binding_count += 1;
        } else if self.deferred_count == 0 {
            let t = self.array_type(system, nodes, e)?;
            if t == NO_NODE || self.array_set(system, nodes, name)? == NO_NODE {
                return Ok(false);
            }
        }
        self.deferred[self.deferred_count] = (*name, e);
        self.deferred_masks[self.deferred_count] = self.binding_const(system, nodes, b)?;
        self.deferred_count += 1;
        Ok(true)
    }

    fn deferred_binding(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        i: usize,
        name: &Name,
        e: u32,
    ) -> Result<(), Fault> {
        self.binding_mask = self.deferred_masks[i];
        let r = self.binding(system, nodes, name, e, false);
        self.binding_mask = 0;
        r
    }

    fn deferred_declaration(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        c: u32,
    ) -> Result<bool, Fault> {
        if self.deferred_count == 0 || !is_head(system, nodes, c, b"set!")? {
            return Ok(false);
        }
        let x = child(system, nodes, c, 1)?;
        let v = next(system, nodes, x)?;
        let name = match symbol(system, nodes, x)? {
            Some(n) => n,
            None => return Ok(false),
        };
        let mut at = 0;
        while at < self.deferred_count && self.deferred[at].0 != name {
            at += 1;
        }
        if at == self.deferred_count || !is_head(system, nodes, v, b"make")? {
            return Ok(false);
        }
        let mut end = at + 1;
        while end < self.deferred_count {
            let (n, e) = self.deferred[end];
            if self.waits_flat(&n)
                || (self.array_type(system, nodes, e)? != NO_NODE
                    && self.array_set(system, nodes, &n)? != NO_NODE)
            {
                break;
            }
            end += 1;
        }
        let mut i = 0;
        while i < end {
            let (n, e) = self.deferred[i];
            if i == at {
                let t = self.array_type(system, nodes, e)?;
                let mut d = Text::new();
                let cn = self.cname(&n)?;
                d.put(cn.get());
                self.declare(system, nodes, t, &d)?;
                self.w(system, b" = ")?;
                self.initializer(system, nodes, v)?;
                self.w(system, b";\n")?;
            } else {
                self.deferred_binding(system, nodes, i, &n, e)?;
            }
            i += 1;
        }
        let mut k = 0;
        while end + k < self.deferred_count {
            self.deferred[k] = self.deferred[end + k];
            self.deferred_masks[k] = self.deferred_masks[end + k];
            k += 1;
        }
        self.deferred_count = k;
        Ok(true)
    }

    fn difference(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        a: u32,
        b: u32,
    ) -> Result<bool, Fault> {
        if !is_head(system, nodes, a, b"sub.wrap")? || !is_head(system, nodes, b, b"the")? {
            return Ok(false);
        }
        let p = child(system, nodes, a, 1)?;
        let q = next(system, nodes, p)?;
        let mut sides = [NO_NODE; 2];
        let mut k = 0;
        while k < 2 {
            let x = if k == 0 { p } else { q };
            if !is_head(system, nodes, x, b"cast")? {
                return Ok(false);
            }
            let t = child(system, nodes, x, 1)?;
            if symbol(system, nodes, t)? != Name::from(b"isize") {
                return Ok(false);
            }
            sides[k] = next(system, nodes, t)?;
            k += 1;
        }
        self.w(system, b"(")?;
        self.expression(system, nodes, sides[0])?;
        self.w(system, b" - ")?;
        self.expression(system, nodes, sides[1])?;
        self.w(system, b")")?;
        Ok(true)
    }

    fn do_test(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        step: u32,
    ) -> Result<Option<u32>, Fault> {
        if step == NO_NODE || !is_head(system, nodes, step, b"if")? {
            return Ok(None);
        }
        let cond = child(system, nodes, step, 1)?;
        let then = next(system, nodes, cond)?;
        let otherwise = next(system, nodes, then)?;
        let empty =
            is_head(system, nodes, then, b"begin")? && child(system, nodes, then, 1)? == NO_NODE;
        let leaves = is_head(system, nodes, otherwise, b"break")?
            && child(system, nodes, otherwise, 1)? == NO_NODE
            && next(system, nodes, otherwise)? == NO_NODE;
        Ok(if empty && leaves { Some(cond) } else { None })
    }

    fn elvis(&mut self, system: &mut System, nodes: &mut Nodes, index: u32) -> Result<bool, Fault> {
        let v = child(system, nodes, index, 1)?;
        let t = first(system, nodes, v)?;
        let name = match symbol(system, nodes, t)? {
            Some(s) => s,
            None => return Ok(false),
        };
        if name.get().len() < 6 || &name.get()[..6] != b"elvis." {
            return Ok(false);
        }
        let a = next(system, nodes, t)?;
        let body = next(system, nodes, v)?;
        if !is_head(system, nodes, body, b"if")? {
            return Ok(false);
        }
        let b = child(system, nodes, body, 3)?;
        self.w(system, b"(")?;
        self.expression(system, nodes, a)?;
        self.w(system, b" ?: ")?;
        self.expression(system, nodes, b)?;
        self.w(system, b")")?;
        Ok(true)
    }

    fn exact_shift(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        x: u32,
        k: u32,
    ) -> Result<bool, Fault> {
        let k = if is_head(system, nodes, k, b"the")? {
            child(system, nodes, k, 2)?
        } else {
            k
        };
        let k = match literal(system, nodes, k)? {
            Some(v) if v >= 0 => v,
            _ => return Ok(false),
        };
        let mut t = [0u8; place::TYPE];
        let tl = place::type_of(system, nodes, &self.places, x, &mut t).map_err(lisp)?;
        let bits = place::type_bits(&t[..tl], (self.long * 8) as u32);
        Ok(tl == 0 || bits >= 32 && k < bits as i128 && unsigned_of(&t[..tl]) == Some(&t[..tl]))
    }

    fn exit_label(&mut self, system: &mut System, n: u32) -> Result<(), Fault> {
        let mut digits = [0u8; 20];
        let d = cap_common::text::number::decimal(n as u64, &mut digits);
        self.w(system, b"cap_break_")?;
        self.w(system, &digits[..d])
    }

    fn expression_node(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        if index == NO_NODE {
            return Err(self.uncovered(&[b"a missing expression"]));
        }
        let n = get(system, nodes, index)?;
        if self.cpp_expression(system, nodes, index)? {
            return Ok(());
        }
        match n.kind {
            Atom::Integer if n.text_length > 0 => {
                return self.typed_integer_literal(system, nodes, index, &n);
            }
            Atom::Decimal if n.text_length > 0 => {
                let mut buf = [0u8; 64];
                if (n.text_length as usize) <= buf.len() {
                    let sl = nodes.text(system, &n, &mut buf).map_err(lisp)?;
                    let tok = &buf[..sl];
                    if let Some(sf) = cap_common::lisp::atom::Atom::suffix(tok) {
                        let num = cap_common::lisp::atom::Atom::number_part(tok);
                        self.w(system, num)?;
                        if sf == b"f32" {
                            self.w(system, b"f")?;
                        }
                        return Ok(());
                    }
                }
                return self.raw(system, nodes, index);
            }
            Atom::Integer | Atom::Decimal => return self.raw(system, nodes, index),
            Atom::Boolean => {
                let truth = boolean_truth(system, nodes, index)?;
                return self.w(
                    system,
                    match (self.cpp, truth) {
                        (true, true) => b"true",
                        (true, false) => b"false",
                        (false, true) => b"1",
                        (false, false) => b"0",
                    },
                );
            }
            Atom::Character => {
                self.number(system, n.value as i128)?;
                return self.w(system, b"U");
            }
            Atom::Bytes => {
                self.w(system, b"((cap_str){ (const unsigned char[]){ ")?;
                let mut i = 0;
                while i < n.text_length {
                    if i > 0 {
                        self.w(system, b", ")?;
                    }
                    let bv = nodes.value(system, &n, i).map_err(lisp)?;
                    self.number(system, bv as i128)?;
                    i += 1;
                }
                if n.text_length == 0 {
                    self.w(system, b"0")?;
                }
                self.w(system, b" }, ")?;
                self.number(system, n.text_length as i128)?;
                return self.w(system, b" })");
            }
            Atom::Text => {
                self.w(system, b"((cap_str){ (const unsigned char *)")?;
                self.raw(system, nodes, index)?;
                self.w(system, b", sizeof(")?;
                self.raw(system, nodes, index)?;
                return self.w(system, b") - 1 })");
            }
            Atom::Symbol => {
                let s = match symbol(system, nodes, index)? {
                    Some(s) => s,
                    None => return Err(self.uncovered(&[b"a symbol"])),
                };
                if s.is(b"nil") {
                    return self.w(system, b"0");
                }
                let sw = s.get();
                if !sw.is_empty() && sw[0] == b':' {
                    let kw = &sw[1..];
                    let mut vi = 0;
                    while vi < self.variant_case_count {
                        if self.variant_cases[vi].0.get() == kw {
                            let qn = self.variant_cases[vi].1;
                            return self.w(system, qn.get());
                        }
                        vi += 1;
                    }
                    if kw == b"None" || kw == b"Err" || kw == b"none" || kw == b"err" {
                        return self.w(system, b"0");
                    }
                    if kw == b"Some" || kw == b"Ok" || kw == b"some" || kw == b"ok" {
                        return self.w(system, b"1");
                    }
                    if let Some(kn) = Name::from(kw) {
                        return self.write_name(system, &kn);
                    }
                }
                let prim_const: Option<&[u8]> = match sw {
                    b"u8.MIN" | b"u16.MIN" | b"u32.MIN" | b"u64.MIN" | b"u128.MIN"
                    | b"usize.MIN" => Some(b"0U"),
                    b"u8.MAX" => Some(b"255U"),
                    b"u16.MAX" => Some(b"65535U"),
                    b"u32.MAX" => Some(b"4294967295U"),
                    b"u64.MAX" => Some(b"18446744073709551615ULL"),
                    b"usize.MAX" => Some(b"((size_t)-1)"),
                    b"i8.MIN" => Some(b"(-128)"),
                    b"i8.MAX" => Some(b"127"),
                    b"i16.MIN" => Some(b"(-32768)"),
                    b"i16.MAX" => Some(b"32767"),
                    b"i32.MIN" => Some(b"(-2147483647 - 1)"),
                    b"i32.MAX" => Some(b"2147483647"),
                    b"i64.MIN" => Some(b"(-9223372036854775807LL - 1)"),
                    b"i64.MAX" => Some(b"9223372036854775807LL"),
                    b"isize.MAX" => Some(b"((ptrdiff_t)((size_t)-1 >> 1))"),
                    b"isize.MIN" => Some(b"(-(ptrdiff_t)((size_t)-1 >> 1) - 1)"),
                    _ => None,
                };
                if let Some(lit) = prim_const {
                    return self.w(system, lit);
                }
                return self.write_name(system, &s);
            }
            Atom::List => {}
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => {
                let f = first(system, nodes, index)?;
                if f == NO_NODE || is_vector(system, nodes, index)? || is_map(system, nodes, index)?
                {
                    return Err(self.uncovered(&[b"this expression"]));
                }
                self.w(system, b"(")?;
                self.expression(system, nodes, f)?;
                self.w(system, b")")?;
                let args = next(system, nodes, f)?;
                return self.arguments(system, nodes, args);
            }
        };
        let w = h.get();
        let a = child(system, nodes, index, 1)?;
        let b = if a == NO_NODE {
            NO_NODE
        } else {
            next(system, nodes, a)?
        };
        if w == b"div.trap" && self.difference(system, nodes, a, b)? {
            return Ok(());
        }
        if w == b"meta" && self.origin(system, nodes, index)? {
            return Ok(());
        }
        if self.atomic_expression(system, nodes, w, a)? {
            return Ok(());
        }
        if w == lower::SHL_MASK.head && b != NO_NODE && !self.exact_shift(system, nodes, a, b)? {
            return self.shifted_left(system, nodes, index, a, b);
        }
        if let Some(l) = lower::lowering(w, self.target())
            && w != lower::SHL_MASK.head
            && let Some(op) = operator(l.to)
            && b != NO_NODE
        {
            return self.lowered(system, nodes, index, l, op, a, b, None);
        }
        if let Some(op) = operator(w)
            && b != NO_NODE
        {
            self.w(system, b"(")?;
            self.expression(system, nodes, a)?;
            self.w(system, op)?;
            self.expression(system, nodes, b)?;
            return self.w(system, b")");
        }
        match w {
            b"the" => self.literal(system, nodes, a, b),
            b"cast" | b"cast.trap" | b"cast.bits" => {
                if self.is_layout_cast(system, nodes, index)? {
                    return self.expression(system, nodes, b);
                }
                if is_head(system, nodes, a, b"ptr")? {
                    let inner = child(system, nodes, a, 1)?;
                    if is_head(system, nodes, inner, b"vla")? {
                        return self.expression(system, nodes, b);
                    }
                }
                self.w(system, b"((")?;
                let empty = Text::new();
                self.declare(system, nodes, a, &empty)?;
                self.w(system, b")")?;
                self.expression(system, nodes, b)?;
                self.w(system, b")")
            }
            b"not" => {
                self.w(system, b"(")?;
                self.keyword(system, b"not", b"")?;
                self.expression(system, nodes, a)?;
                self.w(system, b")")
            }
            b"if" => self.conditional(system, nodes, a, b),
            b"deref" => {
                if a != NO_NODE
                    && let Some(sym) = symbol(system, nodes, a)?
                {
                    let mut vi = 0;
                    while vi < self.volatile_count {
                        if self.volatiles[vi].get() == sym.get() {
                            return self.expression(system, nodes, a);
                        }
                        vi += 1;
                    }
                }
                self.w(system, b"(")?;
                self.keyword(system, b"deref", b"")?;
                self.expression(system, nodes, a)?;
                self.w(system, b")")
            }
            b"addr-of" | b"borrow" | b"borrow-mut" => self.address(system, nodes, a),
            b"slice-from-raw" => {
                if self.c_or_cpp_ns {
                    self.expression(system, nodes, a)
                } else {
                    self.w(system, b"((cap_str){ (const unsigned char *)(")?;
                    self.expression(system, nodes, a)?;
                    self.w(system, b"), (unsigned long)(")?;
                    self.expression(system, nodes, b)?;
                    self.w(system, b") })")
                }
            }
            b"count" => {
                self.w(system, b"((")?;
                self.expression(system, nodes, a)?;
                self.w(system, b").len)")
            }
            b"some?" => {
                self.w(system, b"((")?;
                self.expression(system, nodes, a)?;
                self.w(system, b").tag != 0)")
            }
            b"bytes" => self.expression(system, nodes, a),
            b"byte-array" => {
                let mut count: u64 = 0;
                self.w(system, b"((cap_str){ (const unsigned char[]){ ")?;
                if a != NO_NODE && is_vector(system, nodes, a)? {
                    let mut elem = first(system, nodes, a)?;
                    while elem != NO_NODE {
                        if count > 0 {
                            self.w(system, b", ")?;
                        }
                        self.expression(system, nodes, elem)?;
                        count += 1;
                        elem = next(system, nodes, elem)?;
                    }
                }
                if count == 0 {
                    self.w(system, b"0")?;
                }
                self.w(system, b" }, ")?;
                self.number(system, count as i128)?;
                self.w(system, b" })")
            }
            b"subslice" => {
                let hi = next(system, nodes, b)?;
                self.w(system, b"((cap_str){ ((const unsigned char *)(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b")) + (")?;
                self.expression(system, nodes, b)?;
                self.w(system, b"), ")?;
                if hi != NO_NODE {
                    self.w(system, b"(size_t)((")?;
                    self.expression(system, nodes, hi)?;
                    self.w(system, b") - (")?;
                    self.expression(system, nodes, b)?;
                    self.w(system, b"))")?;
                } else {
                    self.w(system, b"sizeof(")?;
                    self.expression(system, nodes, a)?;
                    self.w(system, b") - (size_t)(")?;
                    self.expression(system, nodes, b)?;
                    self.w(system, b")")?;
                }
                self.w(system, b" })")
            }
            b"if-some" | b"switch" | b"loop" | b"while" => {
                self.statement_expression(system, nodes, index)
            }
            b"return" => {
                self.w(system, b"({ return")?;
                if a != NO_NODE {
                    self.w(system, b" ")?;
                    self.expression(system, nodes, a)?;
                }
                self.w(system, b"; 0; })")
            }
            b"break" => self.w(system, b"({ break; 0; })"),
            b"continue" => self.w(system, b"({ continue; 0; })"),
            b"repeat" => self.w(system, b"((unsigned char[]){ 0 })"),
            b"add" | b"add.sat" | b"sub" | b"sub.sat" | b"mul" | b"mul.sat" | b"fadd" | b"fsub"
            | b"fmul" | b"fdiv" => {
                let sym: &[u8] = if w.starts_with(b"add") || w == b"fadd" {
                    b" + "
                } else if w.starts_with(b"sub") || w == b"fsub" {
                    b" - "
                } else if w == b"fdiv" {
                    b" / "
                } else {
                    b" * "
                };
                self.w(system, b"(")?;
                self.expression(system, nodes, a)?;
                self.w(system, sym)?;
                self.expression(system, nodes, b)?;
                self.w(system, b")")
            }
            b"include-bytes" => self.w(system, b"((cap_str){ (const unsigned char *)\"\", 0 })"),
            b"panic" => self.w(system, b"__builtin_trap()"),
            b"?" => {
                self.w(system, b"({ ")?;
                self.w(system, if self.cpp { b"auto " } else { b"__auto_type " })?;
                self.w(system, b"__cap_try = ")?;
                self.expression(system, nodes, a)?;
                self.w(
                    system,
                    b"; if (__cap_try.tag == 0) return __cap_try; __cap_try.u.ok; })",
                )
            }
            b"index" => {
                let mut is_sl = false;
                if let Some(as_sym) = symbol(system, nodes, a)? {
                    let mut si = 0;
                    while si < self.slice_count {
                        if self.slices[si] == as_sym {
                            is_sl = true;
                            break;
                        }
                        si += 1;
                    }
                }
                self.expression(system, nodes, a)?;
                if is_sl {
                    self.w(system, b".ptr[")?;
                } else {
                    self.w(system, b"[")?;
                }
                self.expression(system, nodes, b)?;
                self.w(system, b"]")
            }
            b"field" => {
                let mut arrow = false;
                if !self.cpp
                    && let Some(as_sym) = symbol(system, nodes, a)?
                {
                    let mut li = 0;
                    while li < self.lease_count {
                        if self.leases[li] == as_sym {
                            arrow = true;
                            break;
                        }
                        li += 1;
                    }
                }
                self.expression(system, nodes, a)?;
                self.w(system, if arrow { b"->" } else { b"." })?;
                if let Some(f) = symbol(system, nodes, b)? {
                    let fw = f.get();
                    let mut dot = 0;
                    while dot < fw.len() && fw[dot] != b'.' {
                        dot += 1;
                    }
                    if dot < fw.len() && dot > 0 {
                        let case_part = &fw[..dot];
                        let field_part = &fw[dot + 1..];
                        self.w(system, b"data.")?;
                        if let Some(cn) = Name::from(case_part) {
                            self.write_name(system, &cn)?;
                        }
                        self.w(system, b".")?;
                        if !field_part.is_empty() && field_part[0].is_ascii_digit() {
                            self.w(system, b"_")?;
                        }
                        if let Some(fnm) = Name::from(field_part) {
                            self.write_name(system, &fnm)?;
                        }
                        Ok(())
                    } else {
                        self.write_name(system, &f)
                    }
                } else if get(system, nodes, b)?.kind == Atom::Integer {
                    self.w(system, b"f")?;
                    self.raw(system, nodes, b)
                } else {
                    Err(self.uncovered(&[b"a field without a name"]))
                }
            }
            b"set!" | b"vreset!" => {
                self.w(system, b"(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b" = ")?;
                self.expression(system, nodes, b)?;
                self.w(system, b")")
            }
            b"begin" => {
                if a == NO_NODE {
                    return self.w(system, b"((void)0)");
                }
                if self.has_statement(system, nodes, index)? {
                    return self.statement_expression(system, nodes, index);
                }
                self.w(system, b"(")?;
                let mut c = a;
                let mut i = 0;
                while c != NO_NODE {
                    if !is_head(system, nodes, c, b"loc")? {
                        if i > 0 {
                            self.w(system, b", ")?;
                        }
                        self.expression(system, nodes, c)?;
                        i += 1;
                    }
                    c = next(system, nodes, c)?;
                }
                self.w(system, b")")
            }
            b"unsafe" => {
                let body = self.unsafe_body(system, nodes, index)?;
                if body == NO_NODE {
                    return self.w(system, b"((void)0)");
                }
                if next(system, nodes, body)? == NO_NODE {
                    return self.expression(system, nodes, body);
                }
                if self.has_statement(system, nodes, index)? {
                    return self.statement_expression(system, nodes, index);
                }
                self.w(system, b"(")?;
                let mut c = body;
                let mut i = 0;
                while c != NO_NODE {
                    if !is_head(system, nodes, c, b"loc")? {
                        if i > 0 {
                            self.w(system, b", ")?;
                        }
                        self.expression(system, nodes, c)?;
                        i += 1;
                    }
                    c = next(system, nodes, c)?;
                }
                self.w(system, b")")
            }
            b"let" => {
                if !is_mut_let(system, nodes, index)?
                    && (self.step(system, nodes, index)?
                        || self.elvis(system, nodes, index)?
                        || self.unsigned_shl(system, nodes, index)?
                        || self.through_place(system, nodes, index)?)
                {
                    return Ok(());
                }
                self.statement_expression(system, nodes, index)
            }
            b"return-address" => self.w(system, b"__builtin_return_address(0)"),
            b"label-address" => {
                self.w(system, b"&&")?;
                match symbol(system, nodes, a)? {
                    Some(l) => self.write_name(system, &l),
                    None => Err(self.uncovered(&[b"`label-address` without a tag"])),
                }
            }
            b"sizeof" | b"alignof" => {
                self.w(
                    system,
                    if w == b"sizeof" {
                        b"sizeof("
                    } else {
                        b"_Alignof("
                    },
                )?;
                if self.cpp && is_head(system, nodes, a, b"typeof")? {
                    let x = child(system, nodes, a, 1)?;
                    self.expression(system, nodes, x)?;
                    return self.w(system, b")");
                }
                let empty = Text::new();
                self.declare(system, nodes, a, &empty)?;
                self.w(system, b")")
            }
            b"offsetof" => {
                self.w(system, b"__builtin_offsetof(")?;
                let empty = Text::new();
                self.declare(system, nodes, a, &empty)?;
                self.w(system, b", ")?;
                self.expression(system, nodes, b)?;
                self.w(system, b")")
            }
            b"make" => {
                self.w(system, b"((")?;
                let empty = Text::new();
                self.declare(system, nodes, a, &empty)?;
                self.w(system, b")")?;
                self.initializer(system, nodes, index)?;
                self.w(system, b")")
            }
            b"compound-lit" | b"compound-literal" => {
                self.w(system, b"((")?;
                let empty = Text::new();
                self.declare(system, nodes, a, &empty)?;
                self.w(system, b")")?;
                if b != NO_NODE && is_head(system, nodes, b, b"make")? {
                    self.initializer(system, nodes, b)?;
                } else {
                    self.compound_initializer(system, nodes, b)?;
                }
                self.w(system, b")")
            }
            b"zero-init" => {
                self.w(system, b"((")?;
                let empty = Text::new();
                self.declare(system, nodes, a, &empty)?;
                self.w(system, b"){ 0 })")
            }
            b"vla-alloc" => {
                self.w(system, b"((")?;
                let empty = Text::new();
                self.declare(system, nodes, a, &empty)?;
                self.w(system, b" *)__builtin_alloca(sizeof(")?;
                self.declare(system, nodes, a, &empty)?;
                self.w(system, b") * (size_t)(")?;
                self.expression(system, nodes, b)?;
                self.w(system, b")))")
            }
            b"vla-restore" => self.w(system, b"((void)0)"),
            b"setjmp" => {
                let raw = a != NO_NODE && is_head(system, nodes, a, b"addr-of")?;
                self.w(system, if raw { b"setjmp((void *)(" } else { b"setjmp(" })?;
                self.expression(system, nodes, a)?;
                self.w(system, if raw { b"))" } else { b")" })
            }
            b"longjmp" => {
                let raw = a != NO_NODE && is_head(system, nodes, a, b"addr-of")?;
                self.w(
                    system,
                    if raw {
                        b"longjmp((void *)("
                    } else {
                        b"longjmp("
                    },
                )?;
                self.expression(system, nodes, a)?;
                self.w(system, if raw { b"), " } else { b", " })?;
                self.expression(system, nodes, b)?;
                self.w(system, b")")
            }
            b"fe-get-round" => self.w(system, b"fegetround()"),
            b"fe-set-round" => {
                self.w(system, b"fesetround(")?;
                self.fenv_arg(system, nodes, a)?;
                self.w(system, b")")
            }
            b"fe-test-except" => {
                self.w(system, b"fetestexcept(")?;
                self.fenv_arg(system, nodes, a)?;
                self.w(system, b")")
            }
            b"fe-clear-except" => {
                self.w(system, b"feclearexcept(")?;
                self.fenv_arg(system, nodes, a)?;
                self.w(system, b")")
            }
            b"va-start" => {
                self.w(system, b"va_start(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b", ")?;
                self.expression(system, nodes, b)?;
                self.w(system, b")")
            }
            b"va-arg" => {
                self.w(system, b"va_arg(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b", ")?;
                let empty = Text::new();
                self.declare(system, nodes, b, &empty)?;
                self.w(system, b")")
            }
            b"va-copy" => {
                self.w(system, b"va_copy(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b", ")?;
                self.expression(system, nodes, b)?;
                self.w(system, b")")
            }
            b"va-end" => {
                self.w(system, b"va_end(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b")")
            }
            b"complex-make" => {
                self.w(system, b"((")?;
                self.expression(system, nodes, a)?;
                self.w(system, b") + (")?;
                self.expression(system, nodes, b)?;
                self.w(system, b") * _Complex_I)")
            }
            b"complex-real" => {
                self.w(system, b"__real__(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b")")
            }
            b"complex-imag" => {
                self.w(system, b"__imag__(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b")")
            }
            b"complex-conj" => {
                self.w(system, b"conj(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b")")
            }
            b"complex-abs" => {
                self.w(system, b"cabs(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b")")
            }
            b"complex-add" | b"complex-sub" | b"complex-mul" | b"complex-div" => {
                let op: &[u8] = match w {
                    b"complex-add" => b" + ",
                    b"complex-sub" => b" - ",
                    b"complex-mul" => b" * ",
                    _ => b" / ",
                };
                self.w(system, b"(")?;
                self.expression(system, nodes, a)?;
                self.w(system, op)?;
                self.expression(system, nodes, b)?;
                self.w(system, b")")
            }
            b"sizeof-val" => {
                self.w(system, b"sizeof(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b")")
            }
            b"alignof-val" => {
                self.w(system, b"_Alignof(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b")")
            }
            b"alloca" => {
                self.w(system, b"__builtin_alloca(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b")")
            }
            b"mem-zero" => {
                self.w(system, b"__builtin_memset(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b", 0, ")?;
                self.expression(system, nodes, b)?;
                self.w(system, b")")
            }
            b"mem-move" => {
                let n = next(system, nodes, b)?;
                self.w(system, b"__builtin_memmove(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b", ")?;
                self.expression(system, nodes, b)?;
                self.w(system, b", ")?;
                self.expression(system, nodes, n)?;
                self.w(system, b")")
            }
            b"mem-cmp" => {
                let n = next(system, nodes, b)?;
                self.w(system, b"__builtin_memcmp(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b", ")?;
                self.expression(system, nodes, b)?;
                self.w(system, b", ")?;
                self.expression(system, nodes, n)?;
                self.w(system, b")")
            }
            b"fneg" | b"neg.wrap" | b"neg.trap" => {
                self.w(system, b"(-(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b"))")
            }
            b"fabs" => {
                self.w(system, b"__builtin_fabs(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b")")
            }
            b"fsqrt" => {
                self.w(system, b"__builtin_sqrt(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b")")
            }
            b"fma" => {
                let c_arg = next(system, nodes, b)?;
                self.w(system, b"__builtin_fma(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b", ")?;
                self.expression(system, nodes, b)?;
                self.w(system, b", ")?;
                self.expression(system, nodes, c_arg)?;
                self.w(system, b")")
            }
            b"select" => {
                let c_arg = next(system, nodes, b)?;
                self.w(system, b"((")?;
                self.expression(system, nodes, a)?;
                self.w(system, b") ? (")?;
                self.expression(system, nodes, b)?;
                self.w(system, b") : (")?;
                self.expression(system, nodes, c_arg)?;
                self.w(system, b"))")
            }
            b"spaceship" => {
                self.w(system, b"(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b" <=> ")?;
                self.expression(system, nodes, b)?;
                self.w(system, b")")
            }
            b"pretty-function" => self.w(system, b"__PRETTY_FUNCTION__"),
            b"tag" => {
                self.w(system, b"(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b").tag")
            }
            b"lambda" if !self.cpp && self.walker.strategy(b"lambda") == Strategy::EnvFnPair => {
                self.c_lambda_expression(system, nodes, a)
            }
            b"base-cast"
                if !self.cpp
                    && self.walker.strategy(b"base-cast") == Strategy::EmbeddedBaseVtable =>
            {
                self.c_base_cast(system, nodes, a, b)
            }
            b"vcall"
                if !self.cpp && self.walker.strategy(b"vcall") == Strategy::EmbeddedBaseVtable =>
            {
                self.c_vcall(system, nodes, a, b)
            }
            b"trap" => self.w(system, b"__builtin_trap()"),
            b"unreachable" => self.w(system, b"__builtin_unreachable()"),
            b"uninit" => Err(self.uncovered(&[b"`uninit` outside a binding"])),
            _ => {
                if forms::is_head(w) && w != b"member" && w != b"requires" {
                    return Err(self.uncovered(&[b"`", w, b"` in an expression"]));
                }
                let mut operands = 0;
                let mut c = a;
                while c != NO_NODE {
                    operands += 1;
                    c = next(system, nodes, c)?;
                }
                if let Some(name) = crate::typing::builtins::builtin_for(w, operands) {
                    self.w(system, name)?;
                    return self.arguments(system, nodes, a);
                }
                self.write_name(system, &h)?;
                self.arguments(system, nodes, a)
            }
        }
    }

    fn fenv_arg(&mut self, system: &mut System, nodes: &mut Nodes, node: u32) -> Result<(), Fault> {
        if let Some(s) = symbol(system, nodes, node)? {
            let mapped: Option<&[u8]> = match s.get() {
                b":rne" | b":tonearest" => Some(b"FE_TONEAREST"),
                b":rtz" | b":towardzero" => Some(b"FE_TOWARDZERO"),
                b":rup" | b":upward" => Some(b"FE_UPWARD"),
                b":rdn" | b":downward" => Some(b"FE_DOWNWARD"),
                b":inexact" => Some(b"FE_INEXACT"),
                b":divbyzero" => Some(b"FE_DIVBYZERO"),
                b":underflow" => Some(b"FE_UNDERFLOW"),
                b":overflow" => Some(b"FE_OVERFLOW"),
                b":invalid" => Some(b"FE_INVALID"),
                b":all" => Some(b"FE_ALL_EXCEPT"),
                _ => None,
            };
            if let Some(m) = mapped {
                return self.w(system, m);
            }
        }
        self.expression(system, nodes, node)
    }

    fn flat_body(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut c: u32,
    ) -> Result<u32, Fault> {
        while is_mut_let(system, nodes, c)? || is_head(system, nodes, c, b"unsafe")? {
            if is_head(system, nodes, c, b"unsafe")? {
                c = self.unsafe_body(system, nodes, c)?;
            } else {
                let v = child(system, nodes, c, 1)?;
                c = next(system, nodes, v)?;
            }
            while c != NO_NODE && is_head(system, nodes, c, b"loc")? {
                c = next(system, nodes, c)?;
            }
            if c == NO_NODE {
                return Ok(NO_NODE);
            }
        }
        if is_head(system, nodes, c, b"tagbody")? {
            return Ok(c);
        }
        Ok(NO_NODE)
    }

    fn flat_set(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        made: bool,
    ) -> Result<u32, Fault> {
        let c = child(system, nodes, self.flat, 1)?;
        flat_set_in(system, nodes, c, name, made)
    }

    fn for_rest(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        cond: u32,
        body: u32,
        step: u32,
    ) -> Result<(), Fault> {
        self.w(system, b";")?;
        if cond != NO_NODE {
            self.w(system, b" ")?;
            self.expression(system, nodes, cond)?;
        }
        self.w(system, b";")?;
        if step != NO_NODE {
            self.w(system, b" ")?;
            self.expression(system, nodes, step)?;
        }
        self.w(system, b") ")?;
        self.loop_body(system, nodes, body)
    }

    fn has_statement(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        let mut c = if is_head(system, nodes, index, b"unsafe")? {
            self.unsafe_body(system, nodes, index)?
        } else {
            child(system, nodes, index, 1)?
        };
        while c != NO_NODE {
            if let Some(h) = head(system, nodes, c)? {
                match h.get() {
                    b"let" | b"while" | b"loop" | b"switch" | b"tagbody" | b"go" | b"return"
                    | b"break" | b"continue" | b"asm" | b"loc" => return Ok(true),
                    b"if" => {
                        let x = child(system, nodes, c, 2)?;
                        if next(system, nodes, x)? == NO_NODE {
                            return Ok(true);
                        }
                    }
                    _ => {}
                }
            }
            c = next(system, nodes, c)?;
        }
        Ok(false)
    }

    fn is_boolean(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        value: bool,
    ) -> Result<bool, Fault> {
        let n = get(system, nodes, index)?;
        if n.kind != Atom::Boolean {
            return Ok(false);
        }
        Ok(boolean_truth(system, nodes, index)? == value)
    }

    fn is_layout_cast(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        c: u32,
    ) -> Result<bool, Fault> {
        if !self.cpp || self.in_generic_body() || !is_head(system, nodes, c, b"cast")? {
            return Ok(false);
        }
        let p = get(system, nodes, c)?.parent;
        if p == NO_NODE || !(is_head(system, nodes, p, b"return")? || is_vector(system, nodes, p)?)
        {
            return Ok(false);
        }
        let t = child(system, nodes, c, 1)?;
        let x = next(system, nodes, t)?;
        Ok(symbol(system, nodes, t)?.is_some()
            && (is_head(system, nodes, x, b"sizeof")? || is_head(system, nodes, x, b"alignof")?))
    }

    fn is_negation(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        i: u32,
    ) -> Result<bool, Fault> {
        if !(is_head(system, nodes, i, b"sub.trap")? || is_head(system, nodes, i, b"sub.wrap")?) {
            return Ok(false);
        }
        let z = child(system, nodes, i, 1)?;
        if !is_head(system, nodes, z, b"the")? {
            return Ok(false);
        }
        let t = child(system, nodes, z, 1)?;
        let v = next(system, nodes, t)?;
        Ok(symbol(system, nodes, t)? == Name::from(b"isize")
            && literal(system, nodes, v)? == Some(0))
    }

    fn is_one(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        if !is_head(system, nodes, index, b"the")? {
            return Ok(false);
        }
        let v = child(system, nodes, index, 2)?;
        Ok(get(system, nodes, v)?.kind == Atom::Integer && literal(system, nodes, v)? == Some(1))
    }

    fn is_param(&self, name: &Name) -> bool {
        let mut i = 0;
        while i < self.param_count {
            if self.params[i] == *name {
                return true;
            }
            i += 1;
        }
        false
    }

    fn is_statement(&self, w: &[u8]) -> bool {
        match w {
            b"loc" | b"fallthrough" | b"begin" | b"let" | b"if" | b"if-constexpr"
            | b"if-consteval" | b"if-some" | b"while" | b"loop" | b"switch" | b"tagbody"
            | b"go" | b"go-indirect" | b"return" | b"break" | b"continue" | b"asm" | b"set!"
            | b"local" | b"for" | b"unreachable" | b"trap" | b"try" | b"throw" | b"rethrow"
            | b"co-return" | b"vla-restore" | b"defer" | b"scope-exit" | b"va-start"
            | b"va-copy" | b"va-end" | b"longjmp" | b"unsafe" => true,
            w => self.cpp && crate::typing::cpp::is_using(w),
        }
    }

    fn is_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        v: i128,
    ) -> Result<bool, Fault> {
        if !is_head(system, nodes, index, b"the")? {
            return Ok(false);
        }
        let t = child(system, nodes, index, 1)?;
        match symbol(system, nodes, t)? {
            Some(s) if s.is(b"i32") => {}
            _ => return Ok(false),
        }
        let x = next(system, nodes, t)?;
        Ok(literal(system, nodes, x)? == Some(v))
    }

    fn jump_word(&self, tag: &Name) -> Option<&'static [u8]> {
        let mut i = self.jump_count;
        while i > 0 {
            i -= 1;
            if self.jumps[i].0 == *tag {
                return Some(self.jumps[i].1);
            }
        }
        None
    }

    fn keyword(
        &mut self,
        system: &mut System,
        head: &'static [u8],
        after: &[u8],
    ) -> Result<(), Fault> {
        self.w(system, spelled(head, Language::C))?;
        self.w(system, after)
    }

    fn literal(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        t: u32,
        v: u32,
    ) -> Result<(), Fault> {
        let n = get(system, nodes, v)?;
        let ty = match symbol(system, nodes, t)? {
            Some(s) => s,
            None => {
                self.w(system, b"((")?;
                let empty = Text::new();
                self.declare(system, nodes, t, &empty)?;
                self.w(system, b")")?;
                self.expression(system, nodes, v)?;
                return self.w(system, b")");
            }
        };
        let tw = ty.get();
        if n.kind == Atom::Decimal {
            self.raw(system, nodes, v)?;
            return if tw == b"f32" {
                self.w(system, b"f")
            } else if tw == b"f128" {
                self.w(system, b"L")
            } else {
                Ok(())
            };
        }
        if n.kind != Atom::Integer {
            self.w(system, b"((")?;
            let empty = Text::new();
            self.declare(system, nodes, t, &empty)?;
            self.w(system, b")")?;
            self.expression(system, nodes, v)?;
            return self.w(system, b")");
        }
        let x = match literal(system, nodes, v)? {
            Some(x) => x,
            None => return Err(self.uncovered(&[b"an integer too large"])),
        };
        let long = self.long == 8;
        let (suffix, min): (&[u8], i128) = match tw {
            b"i32" => (b"", -(1 << 31)),
            b"u32" => (b"U", 0),
            b"i64" => (if long { b"L" } else { b"LL" }, -(1 << 63)),
            b"u64" => (if long { b"UL" } else { b"ULL" }, 0),
            b"long" => (b"L", if long { -(1 << 63) } else { -(1 << 31) }),
            b"unsigned-long" => (b"UL", 0),
            b"long-long" => (b"LL", -(1 << 63)),
            b"unsigned-long-long" => (b"ULL", 0),
            b"char" if !self.cpp => (b"", -(1 << 7)),
            b"int" => (b"", -(1 << 31)),
            b"unsigned" => (b"U", 0),
            _ => (b"?", 0),
        };
        if suffix != b"?" {
            if x == min && x < 0 {
                self.w(system, b"(")?;
                self.number(system, x + 1)?;
                self.w(system, suffix)?;
                self.w(system, b" - 1)")?;
                return Ok(());
            }
            self.number(system, x)?;
            return self.w(system, suffix);
        }
        self.w(system, b"((")?;
        let empty = Text::new();
        self.declare(system, nodes, t, &empty)?;
        self.w(system, b")")?;
        if x < -(1i128 << 63) || x > u64::MAX as i128 {
            return Err(self.uncovered(&[b"a 128-bit constant wider than 64 bits"]));
        }
        self.number(system, x)?;
        self.w(
            system,
            if x > i64::MAX as i128 {
                b"ULL)"
            } else {
                b"LL)"
            },
        )
    }

    fn loop_body(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut index: u32,
    ) -> Result<(), Fault> {
        while is_head(system, nodes, index, b"unsafe")? {
            let u = self.unsafe_body(system, nodes, index)?;
            if u == NO_NODE || next(system, nodes, u)? != NO_NODE {
                break;
            }
            index = u;
        }
        let a = child(system, nodes, index, 1)?;
        let mut pushed = false;
        if is_head(system, nodes, index, b"tagbody")? {
            let tag = next(system, nodes, a)?;
            if let Some(t) = symbol(system, nodes, tag)? {
                self.push_jump(t, b"continue")?;
                pushed = true;
            }
        } else if !is_head(system, nodes, index, b"begin")? {
            return self.statement(system, nodes, index);
        }
        let (value, place) = (self.break_returns, self.rust_loop);
        self.break_returns = false;
        self.rust_loop = 0;
        let r = if a == NO_NODE {
            self.w(system, b";")
        } else {
            self.statement(system, nodes, a)
        };
        self.break_returns = value;
        self.rust_loop = place;
        if pushed {
            self.jump_count -= 1;
        }
        r
    }

    fn loop_items(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        first: u32,
        value: bool,
    ) -> Result<(), Fault> {
        let (saved, renames, place) = (self.break_returns, self.rename_count, self.rust_loop);
        let exit = self.rust_exit;
        self.break_returns = value;
        self.rust_loop = 1;
        self.rust_exit = 0;
        self.w(system, b"{\n")?;
        let r = self.items(system, nodes, first, false, false);
        let label = self.rust_exit;
        self.break_returns = saved;
        self.rename_count = renames;
        self.rust_loop = place;
        self.rust_exit = exit;
        r?;
        self.w(system, b"}")?;
        if label != 0 {
            self.w(system, b"\n")?;
            self.exit_label(system, label)?;
            self.w(system, b": ;")?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn lowered(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        l: lower::Lowering,
        op: &[u8],
        a: u32,
        b: u32,
        casts: Option<(&[u8], &[u8])>,
    ) -> Result<(), Fault> {
        let address = (self.long * 8) as u32;
        let mask = match lower::shift_mask(system, nodes, &self.places, a, address).map_err(lisp)? {
            Some(m) => m,
            None => {
                return Err(self.uncovered(&[
                    b"`",
                    l.head,
                    b"` of an operand whose width is not known",
                ]));
            }
        };
        self.note(system, nodes, index, l.from, l.head)?;
        if let Some((t, u)) = casts {
            self.w(system, b"((")?;
            self.w(system, t)?;
            self.w(system, b")((")?;
            self.w(system, u)?;
            self.w(system, b")")?;
        } else {
            self.w(system, b"(")?;
        }
        self.expression(system, nodes, a)?;
        self.w(system, op)?;
        self.w(system, b"(")?;
        self.expression(system, nodes, b)?;
        self.w(system, b" & ")?;
        let mut digits = [0u8; 20];
        let n = cap_common::text::number::decimal(mask as u64, &mut digits);
        self.w(system, &digits[..n])?;
        self.w(system, if casts.is_some() { b")))" } else { b"))" })
    }

    fn mentions(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        name: &Name,
    ) -> Result<bool, Fault> {
        if index == NO_NODE {
            return Ok(false);
        }
        if let Some(s) = symbol(system, nodes, index)? {
            return Ok(s == *name);
        }
        let n = get(system, nodes, index)?;
        if n.kind != Atom::List {
            return Ok(false);
        }
        if is_head(system, nodes, index, b"field")? {
            let x = child(system, nodes, index, 1)?;
            return self.mentions(system, nodes, x, name);
        }
        let mut c = first(system, nodes, index)?;
        while c != NO_NODE {
            if self.mentions(system, nodes, c, name)? {
                return Ok(true);
            }
            c = next(system, nodes, c)?;
        }
        Ok(false)
    }

    fn note(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        from: Language,
        head: &[u8],
    ) -> Result<(), Fault> {
        let mut note = [0u8; lower::NOTE_LENGTH];
        let n = lower::note(self.target(), from, head, &mut note);
        self.w(system, &note[..n])?;
        if !self.first
            && let Some(f) = &mut self.facts
            && lower::export_fact(system, nodes, f, self.unit, index, from, head).is_err()
        {
            return Err(Fault::new(b"X000", b"cannot write the facts"));
        }
        self.w(system, b" ")
    }

    fn origin(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        let (language, form) = match origin(system, nodes, index).map_err(lisp)? {
            Some(o) => o,
            None => return Ok(false),
        };
        let form = match symbol(system, nodes, form)? {
            Some(h) => h,
            None => return Ok(false),
        };
        self.note(system, nodes, index, language, form.get())?;
        let inner = shape::form_inner(system, nodes, index).map_err(lisp)?;
        self.expression(system, nodes, inner)?;
        Ok(true)
    }

    fn other_keyword(
        &mut self,
        system: &mut System,
        head: &'static [u8],
        role: &'static [u8],
        before: &[u8],
        after: &[u8],
    ) -> Result<(), Fault> {
        self.w(system, before)?;
        self.w(system, keyword(head, role, Language::C))?;
        self.w(system, after)
    }

    fn push_jump(&mut self, tag: Name, word: &'static [u8]) -> Result<(), Fault> {
        if self.jump_count == 64 {
            return Err(Fault::new(
                b"R010",
                b"loops and switches nested more than 64 deep",
            ));
        }
        self.jumps[self.jump_count] = (tag, word);
        self.jump_count += 1;
        Ok(())
    }

    fn returns_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(true),
        };
        let (from, both) = match h.get() {
            b"begin" => (1, false),
            b"let" => (2, false),
            b"if" => (2, true),
            b"unsafe" => {
                let mut c = self.unsafe_body(system, nodes, index)?;
                let mut last = NO_NODE;
                while c != NO_NODE {
                    if !is_head(system, nodes, c, b"loc")? {
                        last = c;
                    }
                    c = next(system, nodes, c)?;
                }
                return Ok(last != NO_NODE && self.returns_value(system, nodes, last)?);
            }
            w => return Ok(!self.is_statement(w)),
        };
        let mut c = child(system, nodes, index, from)?;
        if both {
            let otherwise = next(system, nodes, c)?;
            return Ok(otherwise != NO_NODE
                && self.returns_value(system, nodes, c)?
                && self.returns_value(system, nodes, otherwise)?);
        }
        let mut last = NO_NODE;
        while c != NO_NODE {
            if !is_head(system, nodes, c, b"loc")? {
                last = c;
            }
            c = next(system, nodes, c)?;
        }
        Ok(last != NO_NODE && self.returns_value(system, nodes, last)?)
    }

    fn same(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        a: u32,
        b: u32,
    ) -> Result<bool, Fault> {
        let x = get(system, nodes, a)?;
        let y = get(system, nodes, b)?;
        if x.length != y.length || x.length > 1024 {
            return Ok(false);
        }
        let mut s = [0u8; 1024];
        let mut t = [0u8; 1024];
        let k = text_of(system, nodes, a, &mut s)?;
        let l = text_of(system, nodes, b, &mut t)?;
        Ok(s[..k] == t[..l])
    }

    fn shifted_left(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        x: u32,
        y: u32,
    ) -> Result<(), Fault> {
        let mut t = [0u8; place::TYPE];
        let tl = place::type_of(system, nodes, &self.places, x, &mut t).map_err(lisp)?;
        let bits = place::type_bits(&t[..tl], (self.long * 8) as u32);
        let refused: &[&[u8]] = &[b"`shl.mask` of an operand whose type is not a known integer"];
        let u = match unsigned_of(&t[..tl]) {
            Some(u) => u,
            None => return Err(self.uncovered(refused)),
        };
        let casts = if u == &t[..tl] && bits >= 32 {
            None
        } else {
            match (self.base(&t[..tl]), self.base(u)) {
                (Some(tc), Some(uc)) => Some((tc, uc)),
                _ => return Err(self.uncovered(refused)),
            }
        };
        self.lowered(system, nodes, index, lower::SHL_MASK, b" << ", x, y, casts)
    }

    fn statement_expression(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        self.w(system, b"({\n")?;
        let saved = self.rename_count;
        let tail = self.tail_value;
        self.tail_value = true;
        let r = if is_head(system, nodes, index, b"begin")? {
            let a = child(system, nodes, index, 1)?;
            self.items(system, nodes, a, false, false)
        } else if is_head(system, nodes, index, b"unsafe")? {
            let a = self.unsafe_body(system, nodes, index)?;
            self.items(system, nodes, a, false, false)
        } else if is_head(system, nodes, index, b"let")? {
            let v = child(system, nodes, index, 1)?;
            match self.bindings(system, nodes, v, false) {
                Ok(()) => {
                    let body = next(system, nodes, v)?;
                    self.items(system, nodes, body, false, false)
                }
                Err(e) => Err(e),
            }
        } else {
            self.statement(system, nodes, index)?;
            self.w(system, b"\n0;\n")
        };
        self.rename_count = saved;
        self.tail_value = tail;
        r?;
        self.w(system, b"})")
    }

    fn statement_node(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        returning: bool,
    ) -> Result<(), Fault> {
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => {
                self.expression(system, nodes, index)?;
                return self.w(system, b";");
            }
        };
        let a = child(system, nodes, index, 1)?;
        let b = if a == NO_NODE {
            NO_NODE
        } else {
            next(system, nodes, a)?
        };
        match h.get() {
            w if self.cpp && crate::typing::cpp::is_using(w) => {
                self.cpp_using_form(system, nodes, index)
            }
            b"local" if self.cpp => self.cpp_generic_local(system, nodes, a),
            b"for" if self.in_generic_body() => self.cpp_generic_for(system, nodes, a),
            b"loc" | b"fallthrough" => Ok(()),
            b"unsafe" => {
                let body = self.unsafe_body(system, nodes, index)?;
                if body == NO_NODE {
                    return self.w(system, b";");
                }
                if next(system, nodes, body)? == NO_NODE {
                    self.returning = returning;
                    return self.statement(system, nodes, body);
                }
                self.w(system, b"{\n")?;
                let saved = self.rename_count;
                let r = self.items(system, nodes, body, false, returning);
                self.rename_count = saved;
                r?;
                self.w(system, b"}")
            }
            b"begin" => {
                if a == NO_NODE {
                    if self.statics_at_places {
                        return self.next_static(system);
                    }
                    return self.w(system, b";");
                }
                if self.as_for(system, nodes, index)? {
                    return Ok(());
                }
                self.w(system, b"{\n")?;
                let saved = self.rename_count;
                let r = self.items(system, nodes, a, false, returning);
                self.rename_count = saved;
                r?;
                self.w(system, b"}")
            }
            b"meta" if self.plain_atomic(system, nodes, a)? => self.w(system, b";"),
            b"let" => {
                if !is_mut_let(system, nodes, index)? && self.through_place(system, nodes, index)? {
                    return self.w(system, b";");
                }
                self.w(system, b"{\n")?;
                let saved = self.rename_count;
                let r = self.bindings(system, nodes, a, false);
                let r = match r {
                    Ok(()) => self.items(system, nodes, b, false, returning),
                    Err(e) => Err(e),
                };
                self.rename_count = saved;
                r?;
                self.w(system, b"}")
            }
            b"if" | b"if-constexpr" => {
                let mut c = next(system, nodes, b)?;
                if h.is(b"if-constexpr") {
                    self.keyword(system, b"if", b" constexpr (")?;
                    if c != NO_NODE
                        && is_head(system, nodes, c, b"begin")?
                        && child(system, nodes, c, 1)? == NO_NODE
                    {
                        c = NO_NODE;
                    }
                } else {
                    self.keyword(system, b"if", b" (")?;
                }
                self.expression(system, nodes, a)?;
                self.w(system, b") ")?;
                let inner = if is_head(system, nodes, b, b"if")? {
                    child(system, nodes, b, 2)?
                } else {
                    NO_NODE
                };
                let brace =
                    c != NO_NODE && inner != NO_NODE && next(system, nodes, inner)? == NO_NODE;
                if brace {
                    self.w(system, b"{ ")?;
                }
                self.returning = returning;
                self.statement(system, nodes, b)?;
                if brace {
                    self.w(system, b" }")?;
                }
                if c != NO_NODE {
                    self.other_keyword(system, b"if", b"else", b" ", b" ")?;
                    self.returning = returning;
                    self.statement(system, nodes, c)?;
                }
                Ok(())
            }
            b"if-some" => {
                let bind = first(system, nodes, a)?;
                let opt = next(system, nodes, bind)?;
                let c = next(system, nodes, b)?;
                self.w(system, b"{\n")?;
                self.w(system, if self.cpp { b"auto " } else { b"__auto_type " })?;
                self.w(system, b"__cap_opt = ")?;
                self.expression(system, nodes, opt)?;
                self.w(system, b";\nif (__cap_opt.tag != 0) {\n")?;
                if let Some(bs) = symbol(system, nodes, bind)? {
                    let bc = self.cname(&bs)?;
                    self.w(system, if self.cpp { b"auto " } else { b"__auto_type " })?;
                    self.w(system, bc.get())?;
                    self.w(system, b" = __cap_opt.value;\n")?;
                }
                self.returning = returning;
                self.statement(system, nodes, b)?;
                self.w(system, b"\n}")?;
                if c != NO_NODE {
                    self.w(system, b" else {\n")?;
                    self.returning = returning;
                    self.statement(system, nodes, c)?;
                    self.w(system, b"\n}")?;
                }
                self.w(system, b"\n}")
            }
            b"while" => {
                if !self.c_loop(system, nodes, b)? {
                    self.keyword(system, b"while", b" (")?;
                    self.expression(system, nodes, a)?;
                    self.w(system, b") ")?;
                    return self.loop_items(system, nodes, b, false);
                }
                let step = next(system, nodes, b)?;
                if step == NO_NODE {
                    self.keyword(system, b"while", b" (")?;
                    self.expression(system, nodes, a)?;
                    self.w(system, b") ")?;
                } else {
                    self.other_keyword(system, b"while", b"for", b"", b" (; ")?;
                    self.expression(system, nodes, a)?;
                    self.w(system, b"; ")?;
                    self.expression(system, nodes, step)?;
                    self.w(system, b") ")?;
                }
                self.loop_body(system, nodes, b)
            }
            b"loop" => {
                if !self.c_loop(system, nodes, a)? {
                    self.other_keyword(system, b"loop", b"for", b"", b" (;;) ")?;
                    return self.loop_items(system, nodes, a, returning);
                }
                let step = b;
                if let Some(cond) = self.do_test(system, nodes, step)? {
                    self.other_keyword(system, b"loop", b"do", b"", b" ")?;
                    self.loop_body(system, nodes, a)?;
                    self.w(system, b" ")?;
                    self.keyword(system, b"while", b" (")?;
                    self.expression(system, nodes, cond)?;
                    return self.w(system, b");");
                }
                self.other_keyword(system, b"loop", b"for", b"", b" (;;")?;
                if step != NO_NODE {
                    self.w(system, b" ")?;
                    self.expression(system, nodes, step)?;
                }
                self.w(system, b") ")?;
                self.loop_body(system, nodes, a)
            }
            b"switch" => self.switch(system, nodes, index, &Name::new(), returning),
            b"tagbody" => {
                if is_head(system, nodes, a, b"switch")?
                    && b != NO_NODE
                    && next(system, nodes, b)? == NO_NODE
                    && let Some(end) = symbol(system, nodes, b)?
                {
                    return self.switch(system, nodes, a, &end, returning);
                }
                self.tagbody(system, nodes, a)
            }
            b"go" => {
                let l = match symbol(system, nodes, a)? {
                    Some(l) => l,
                    None => return Err(self.uncovered(&[b"`go` without a tag"])),
                };
                if let Some(k) = self.jump_word(&l) {
                    self.w(system, k)?;
                    return self.w(system, b";");
                }
                self.keyword(system, b"go", b" ")?;
                self.write_name(system, &l)?;
                self.w(system, b";")
            }
            b"go-indirect" => {
                self.w(system, b"goto *")?;
                self.expression(system, nodes, a)?;
                self.w(system, b";")
            }
            b"return" => {
                if a == NO_NODE {
                    return self.keyword(system, b"return", b";");
                }
                self.keyword(system, b"return", b" ")?;
                self.expression(system, nodes, a)?;
                self.w(system, b";")
            }
            b"break" if a != NO_NODE => {
                if !self.break_returns {
                    self.w(system, b"{ (void)(")?;
                    self.expression(system, nodes, a)?;
                    return self.w(system, b"); break; }");
                }
                self.keyword(system, b"return", b" ")?;
                self.expression(system, nodes, a)?;
                self.w(system, b";")
            }
            b"break" if self.rust_loop == 2 => self.break_out(system, nodes, index),
            b"break" => self.keyword(system, b"break", b";"),
            b"continue" => self.keyword(system, b"continue", b";"),
            b"asm" => self.asm(system, nodes, index),
            b"try" if self.cpp => self.cpp_try(system, nodes, a, returning),
            b"throw" if self.cpp => {
                self.w(system, b"throw")?;
                if a != NO_NODE {
                    self.w(system, b" ")?;
                    self.expression(system, nodes, a)?;
                }
                self.w(system, b";")
            }
            b"rethrow" if self.cpp => self.w(system, b"throw;"),
            b"co-return" if self.cpp => {
                self.w(system, b"co_return")?;
                if a != NO_NODE {
                    self.w(system, b" ")?;
                    self.expression(system, nodes, a)?;
                }
                self.w(system, b";")
            }
            b"if-consteval" if self.cpp => {
                self.w(system, b"if consteval ")?;
                let wrap_a = !is_head(system, nodes, a, b"begin")?;
                if wrap_a {
                    self.w(system, b"{ ")?;
                }
                self.returning = returning;
                self.statement(system, nodes, a)?;
                if wrap_a {
                    self.w(system, b" }")?;
                }
                if b != NO_NODE {
                    self.w(system, b" else ")?;
                    let wrap_b = !is_head(system, nodes, b, b"begin")?;
                    if wrap_b {
                        self.w(system, b"{ ")?;
                    }
                    self.returning = returning;
                    self.statement(system, nodes, b)?;
                    if wrap_b {
                        self.w(system, b" }")?;
                    }
                }
                Ok(())
            }
            b"vla-restore" => self.w(system, b";"),
            b"defer" | b"scope-exit" => {
                self.w(system, b"{\n")?;
                let saved = self.rename_count;
                let r = self.items(system, nodes, a, false, false);
                self.rename_count = saved;
                r?;
                self.w(system, b"}")
            }
            b"match"
                if !self.cpp && self.walker.strategy(b"match") == Strategy::TaggedStructUnion =>
            {
                self.c_match_statement(system, nodes, a, b, returning)
            }
            _ => {
                self.expression(system, nodes, index)?;
                self.w(system, b";")
            }
        }
    }

    fn step(&mut self, system: &mut System, nodes: &mut Nodes, index: u32) -> Result<bool, Fault> {
        let v = child(system, nodes, index, 1)?;
        let t = first(system, nodes, v)?;
        if t == NO_NODE {
            return Ok(false);
        }
        let p = next(system, nodes, t)?;
        let set = next(system, nodes, v)?;
        if set == NO_NODE || !is_head(system, nodes, set, b"set!")? {
            return Ok(false);
        }
        let last = next(system, nodes, set)?;
        if last == NO_NODE
            || next(system, nodes, last)? != NO_NODE
            || next(system, nodes, p)? != NO_NODE
        {
            return Ok(false);
        }
        let tn = symbol(system, nodes, t)?;
        if tn.is_none() || symbol(system, nodes, last)? != tn {
            return Ok(false);
        }
        let target = child(system, nodes, set, 1)?;
        let value = next(system, nodes, target)?;
        if !self.same(system, nodes, target, p)? {
            return Ok(false);
        }
        let mut up = 0;
        if let Some(h) = head(system, nodes, value)? {
            let w = h.get();
            let add = w == b"add.trap" || w == b"add.wrap";
            let sub = w == b"sub.trap" || w == b"sub.wrap";
            if add || sub {
                let x = child(system, nodes, value, 1)?;
                let one = next(system, nodes, x)?;
                if self.same(system, nodes, x, p)? && self.is_one(system, nodes, one)? {
                    up = if add { 1 } else { -1 };
                }
            } else if w == b"addr-of" {
                let ix = child(system, nodes, value, 1)?;
                if is_head(system, nodes, ix, b"index")? {
                    let x = child(system, nodes, ix, 1)?;
                    let k = next(system, nodes, x)?;
                    if self.same(system, nodes, x, p)? && is_head(system, nodes, k, b"the")? {
                        let kv = child(system, nodes, k, 2)?;
                        match literal(system, nodes, kv)? {
                            Some(1) => up = 1,
                            Some(-1) => up = -1,
                            _ => {}
                        }
                    }
                }
            }
        }
        if up == 0 {
            return Ok(false);
        }
        self.w(system, b"(")?;
        self.expression(system, nodes, p)?;
        self.w(system, if up > 0 { b"++)" } else { b"--)" })?;
        Ok(true)
    }

    fn switch(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        end: &Name,
        returning: bool,
    ) -> Result<(), Fault> {
        let e = child(system, nodes, index, 1)?;
        let pushed = !end.is_empty();
        if pushed {
            self.push_jump(*end, b"break")?;
        }
        self.keyword(system, b"switch", b" (")?;
        self.expression(system, nodes, e)?;
        self.w(system, b") {\n")?;
        let place = self.rust_loop;
        if place == 1 {
            self.rust_loop = 2;
        }
        let mut c = next(system, nodes, e)?;
        let mut r = Ok(());
        while c != NO_NODE && r.is_ok() {
            r = self.clause(system, nodes, c, returning);
            c = next(system, nodes, c)?;
        }
        self.rust_loop = place;
        if pushed {
            self.jump_count -= 1;
        }
        r?;
        self.w(system, b"}")
    }

    fn tagbody(&mut self, system: &mut System, nodes: &mut Nodes, c: u32) -> Result<(), Fault> {
        self.w(system, b"{\n")?;
        self.tagbody_items(system, nodes, c)?;
        self.w(system, b"}")
    }

    fn take_bound(&mut self, name: &Name) -> bool {
        let mut k = 0;
        while k < self.bound_count {
            if self.bound_names[k] == *name {
                self.bound_names[k] = self.bound_names[self.bound_count - 1];
                self.bound_count -= 1;
                return true;
            }
            k += 1;
        }
        false
    }

    fn target(&self) -> Language {
        if self.cpp { Language::Cpp } else { Language::C }
    }

    fn through_place(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        let v = child(system, nodes, index, 1)?;
        let t = first(system, nodes, v)?;
        let mut set = next(system, nodes, v)?;
        if t == NO_NODE || set == NO_NODE || next(system, nodes, set)? != NO_NODE {
            return Ok(false);
        }
        while is_head(system, nodes, set, b"unsafe")? {
            let u = self.unsafe_body(system, nodes, set)?;
            if u == NO_NODE || next(system, nodes, u)? != NO_NODE {
                return Ok(false);
            }
            set = u;
        }
        let p = next(system, nodes, t)?;
        let name = match symbol(system, nodes, t)? {
            Some(n) if n.get().starts_with(b"t.") => n,
            _ => return Ok(false),
        };
        if next(system, nodes, p)? != NO_NODE
            || !is_head(system, nodes, p, b"addr-of")?
            || !is_head(system, nodes, set, b"set!")?
        {
            return Ok(false);
        }
        let target = child(system, nodes, set, 1)?;
        let value = next(system, nodes, target)?;
        let through = child(system, nodes, target, 1)?;
        if !is_head(system, nodes, target, b"deref")?
            || symbol(system, nodes, through)? != Some(name)
        {
            return Ok(false);
        }
        let place = child(system, nodes, p, 1)?;
        let mut op: &[u8] = b"";
        let mut rest = value;
        if let Some(h) = head(system, nodes, value)?
            && let Some(o) = operator(h.get())
            && compound(o)
        {
            let x = child(system, nodes, value, 1)?;
            let y = next(system, nodes, x)?;
            if y != NO_NODE
                && next(system, nodes, y)? == NO_NODE
                && self.same(system, nodes, x, target)?
            {
                op = o;
                rest = y;
            }
        }
        if self.mentions(system, nodes, rest, &name)? {
            return Ok(false);
        }
        self.w(system, b"(")?;
        self.expression(system, nodes, place)?;
        if op.is_empty() {
            self.w(system, b" = ")?;
        } else {
            self.w(system, &op[..op.len() - 1])?;
            self.w(system, b"= ")?;
        }
        self.expression(system, nodes, rest)?;
        self.w(system, b")")?;
        Ok(true)
    }

    fn typed_integer_literal(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        n: &cap_common::lisp::node::Node,
    ) -> Result<(), Fault> {
        let mut buf = [0u8; 64];
        let sl = if (n.text_length as usize) <= buf.len() {
            match nodes.text(system, n, &mut buf) {
                Ok(k) => k,
                Err(e) => return Err(lisp(e)),
            }
        } else {
            return self.raw(system, nodes, index);
        };
        let tok = &buf[..sl];
        let tw: &[u8] = cap_common::lisp::atom::Atom::suffix(tok).unwrap_or(b"");
        if tw.is_empty() {
            let needs_rewrite = (!tok.is_empty() && tok[tok.len() - 1] == b'N')
                || tok.starts_with(b"2r")
                || tok.starts_with(b"8r")
                || tok.starts_with(b"16r")
                || tok.starts_with(b"-2r")
                || tok.starts_with(b"-8r")
                || tok.starts_with(b"-16r");
            if !needs_rewrite {
                return self.raw(system, nodes, index);
            }
            let x = match literal(system, nodes, index)? {
                Some(v) => v,
                None => return Err(self.uncovered(&[b"an integer too large"])),
            };
            self.number(system, x)?;
            if x > i64::MAX as i128 {
                return self.w(system, if self.long == 8 { b"UL" } else { b"ULL" });
            }
            return Ok(());
        }
        let x = match literal(system, nodes, index)? {
            Some(v) => v,
            None => return Err(self.uncovered(&[b"an integer too large"])),
        };
        let long = self.long == 8;
        let (suffix, min): (&[u8], i128) = match tw {
            b"i32" => (b"", -(1 << 31)),
            b"u32" => (b"U", 0),
            b"i64" => (if long { b"L" } else { b"LL" }, -(1 << 63)),
            b"u64" => (if long { b"UL" } else { b"ULL" }, 0),
            b"usize" => (if long { b"UL" } else { b"U" }, 0),
            b"isize" => (
                if long { b"L" } else { b"" },
                if long { -(1 << 63) } else { -(1 << 31) },
            ),
            _ => (b"?", 0),
        };
        if suffix != b"?" {
            if x == min && x < 0 {
                self.w(system, b"(")?;
                self.number(system, x + 1)?;
                self.w(system, suffix)?;
                self.w(system, b" - 1)")?;
                return Ok(());
            }
            self.number(system, x)?;
            return self.w(system, suffix);
        }
        let cast: &[u8] = match tw {
            b"i8" => b"signed char",
            b"u8" => b"unsigned char",
            b"i16" => b"short",
            b"u16" => b"unsigned short",
            _ => return self.raw(system, nodes, index),
        };
        self.w(system, b"((")?;
        self.w(system, cast)?;
        self.w(system, b")")?;
        self.number(system, x)?;
        self.w(system, b")")
    }

    fn unsigned_shl(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        let v = child(system, nodes, index, 1)?;
        let t = first(system, nodes, v)?;
        let name = match symbol(system, nodes, t)? {
            Some(s) => s,
            None => return Ok(false),
        };
        if name.get().len() < 6 || &name.get()[..6] != b"shift." {
            return Ok(false);
        }
        let k = next(system, nodes, t)?;
        let body = next(system, nodes, v)?;
        if !is_head(system, nodes, body, b"shl.trap")? {
            return Ok(false);
        }
        let masked = child(system, nodes, body, 1)?;
        if !is_head(system, nodes, masked, b"and")? {
            return Ok(false);
        }
        let x = child(system, nodes, masked, 1)?;
        self.w(system, b"(")?;
        self.expression(system, nodes, x)?;
        self.w(system, b" << ")?;
        self.expression(system, nodes, k)?;
        self.w(system, b")")?;
        Ok(true)
    }

    fn value_tail(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        if let Some(h) = head(system, nodes, index)?
            && self.is_statement(h.get())
        {
            return Ok(false);
        }
        self.keyword(system, b"return", b" ")?;
        self.expression(system, nodes, index)?;
        self.w(system, b";")?;
        Ok(true)
    }

    fn waits_flat(&self, name: &Name) -> bool {
        let mut i = 0;
        while i < self.flat_binding_count {
            if self.flat_bindings[i] == *name {
                return true;
            }
            i += 1;
        }
        false
    }
}

fn boolean_truth(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<bool, Fault> {
    let mut t = [0u8; 2];
    let k = text_of(system, nodes, index, &mut t)?;
    Ok((k == 2 && t[1] == b't') || (k > 0 && t[0] == b't'))
}

fn compound(o: &[u8]) -> bool {
    match o {
        b" + " | b" - " | b" * " | b" / " | b" % " | b" << " | b" >> " | b" & " | b" | "
        | b" ^ " => true,
        _ => false,
    }
}

fn flat_set_in(
    system: &mut System,
    nodes: &mut Nodes,
    mut c: u32,
    name: &Name,
    made: bool,
) -> Result<u32, Fault> {
    while c != NO_NODE {
        let inner = crate::export::cpp::flat_tagbody_of(system, nodes, c)?;
        if inner != NO_NODE {
            let first = child(system, nodes, inner, 1)?;
            let found = flat_set_in(system, nodes, first, name, made)?;
            if found != NO_NODE {
                return Ok(found);
            }
        } else if is_head(system, nodes, c, b"unsafe")? {
            let a = child(system, nodes, c, 1)?;
            let body = if a != NO_NODE && is_map(system, nodes, a)? {
                next(system, nodes, a)?
            } else {
                a
            };
            let found = flat_set_in(system, nodes, body, name, made)?;
            if found != NO_NODE {
                return Ok(found);
            }
        } else if is_head(system, nodes, c, b"set!")? {
            let x = child(system, nodes, c, 1)?;
            let v = next(system, nodes, x)?;
            if symbol(system, nodes, x)? == Some(*name)
                && (!made || is_head(system, nodes, v, b"make")?)
            {
                return Ok(c);
            }
        }
        c = next(system, nodes, c)?;
    }
    Ok(NO_NODE)
}

fn operator(w: &[u8]) -> Option<&'static [u8]> {
    match spelling(w, Language::C) {
        Some(s) if s.starts_with(b" ") => Some(s),
        _ => None,
    }
}

fn unsigned_of(t: &[u8]) -> Option<&'static [u8]> {
    Some(match t {
        b"i8" | b"u8" | b"char" => b"u8",
        b"i16" | b"u16" => b"u16",
        b"i32" | b"u32" => b"u32",
        b"i64" | b"u64" => b"u64",
        b"i128" | b"u128" => b"u128",
        b"isize" | b"usize" => b"usize",
        b"long" | b"unsigned-long" => b"unsigned-long",
        b"long-long" | b"unsigned-long-long" => b"unsigned-long-long",
        _ => return None,
    })
}
