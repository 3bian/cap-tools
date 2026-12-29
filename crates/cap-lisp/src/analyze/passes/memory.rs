// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::analyze::analyze::Check;
use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{ATOM, DECIMAL, INTEGER, Shape, Ty, UNKNOWN, VOLATILE};
use crate::types::types::{BOOL, LABEL, NEVER, UNIT, USIZE, text};

use super::{ARITHMETIC, COMPARE, one_of};

const DEPTH: usize = 64;

const RENAMED: [(&[u8], &[u8]); 20] = [
    (b"atomic-load", b"(deref a), a of type (atom T)"),
    (b"atomic-store", b"(reset! a v)"),
    (b"atomic-swap", b"(reset-vals! a v)"),
    (b"atomic-compare-exchange", b"(compare-and-set! a old new)"),
    (b"volatile-load", b"(deref v), v of type (volatile T)"),
    (b"volatile-store", b"(vreset! v x)"),
    (
        b"lt.s",
        b"(lt a b), signed or unsigned as the operands' type is",
    ),
    (
        b"lt.u",
        b"(lt a b), signed or unsigned as the operands' type is",
    ),
    (
        b"le.s",
        b"(le a b), signed or unsigned as the operands' type is",
    ),
    (
        b"le.u",
        b"(le a b), signed or unsigned as the operands' type is",
    ),
    (
        b"gt.s",
        b"(gt a b), signed or unsigned as the operands' type is",
    ),
    (
        b"gt.u",
        b"(gt a b), signed or unsigned as the operands' type is",
    ),
    (
        b"ge.s",
        b"(ge a b), signed or unsigned as the operands' type is",
    ),
    (
        b"ge.u",
        b"(ge a b), signed or unsigned as the operands' type is",
    ),
    (
        b"cast.zext",
        b"(cast T e), extended by the source type's sign",
    ),
    (
        b"cast.sext",
        b"(cast T e), extended by the source type's sign",
    ),
    (b"cast.trunc", b"(cast T e)"),
    (b"+", b"(add.trap a b)"),
    (b"-", b"(sub.trap a b)"),
    (b"*", b"(mul.trap a b)"),
];

impl Check {
    fn asm_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let (_, operands) = crate::shape::shape::asm_parts(system, nodes, node.first)?;
        if operands == NO_NODE {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                node.first,
                &[b"the shape is (asm {attrs} [operands] form...), the map optional"],
            )?;
            return Ok(UNIT);
        }
        let mut at = nodes.get(system, operands)?.next;
        while at != NO_NODE {
            let f = nodes.get(system, at)?;
            let good = f.kind == Kind::Text
                || (f.kind == Kind::List
                    && f.first != NO_NODE
                    && nodes.get(system, f.first)?.kind == Kind::Symbol);
            if !good {
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E002",
                    at,
                    &[b"an asm form is an assembly LISP form or a string of assembler text"],
                )?;
            }
            at = f.next;
        }
        Ok(UNIT)
    }

    fn atom_form_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        h: &[u8],
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let head = nodes.get(system, node.first)?;
        let operands = node.children - 1;
        let swap = h == b"swap!" || h == b"swap-vals!" || h == b"vswap!";
        let (fits, shape): (bool, &[u8]) = match h {
            b"reset!" => (operands == 2, b"(reset! ATOM VALUE)"),
            b"reset-vals!" => (operands == 2, b"(reset-vals! ATOM VALUE)"),
            b"compare-and-set!" => (operands == 3, b"(compare-and-set! ATOM OLD NEW)"),
            b"compare-and-set-vals!" => {
                (operands == 3, b"(compare-and-set-vals! ATOM EXPECTED NEW)")
            }
            b"vreset!" => (operands == 2, b"(vreset! VOLATILE VALUE)"),
            b"vswap!" => (operands >= 2, b"(vswap! VOLATILE F X...)"),
            b"swap!" => (operands >= 2, b"(swap! ATOM F X...)"),
            _ => (operands >= 2, b"(swap-vals! ATOM F X...)"),
        };
        if !fits {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                node.first,
                &[b"the shape is ", shape],
            )?;
            return Ok(UNKNOWN);
        }
        let volatile = h[0] == b'v';
        let a = head.next;
        let t = self.atom_operand(system, nodes, a, volatile, h, report)?;
        let next = nodes.get(system, a)?.next;
        if swap {
            self.swap_function(system, nodes, next, t, h, report)?;
        } else {
            let mut at = next;
            while at != NO_NODE {
                let have = self.type_of(system, nodes, at, report)?;
                self.expect(system, nodes, at, have, t, report)?;
                at = nodes.get(system, at)?.next;
            }
        }
        if h == b"compare-and-set!" {
            return Ok(BOOL);
        }
        if t == UNKNOWN {
            return Ok(UNKNOWN);
        }
        if h == b"swap-vals!" {
            return self.types.pair_of(system, t);
        }
        if h == b"compare-and-set-vals!" {
            return self.types.tuple_of(system, BOOL, t);
        }
        Ok(t)
    }

    pub(crate) fn atom_misused(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        ty: Ty,
        report: &mut Report,
    ) -> Result<bool, Error> {
        let what: &[u8] = match self.wrapped(system, ty)? {
            Some((ATOM, _)) => b"an atom is read only with (deref a) and changed only with reset!, reset-vals!, compare-and-set!, compare-and-set-vals!, swap! or swap-vals!",
            Some(_) => b"a volatile is read only with (deref v) and written only with vreset! or vswap!",
            None => return Ok(false),
        };
        self.type_error(system, nodes, report, b"E005", index, &[what])?;
        Ok(true)
    }

    fn atom_operand(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        a: u32,
        volatile: bool,
        h: &[u8],
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let want = if volatile { VOLATILE } else { ATOM };
        self.atom_place = a;
        let at = self.type_of(system, nodes, a, report)?;
        if at == UNKNOWN {
            return Ok(UNKNOWN);
        }
        if let Some((mode, t)) = self.wrapped(system, at)?
            && mode == want
        {
            return Ok(t);
        }
        if at != INTEGER && at != DECIMAL {
            let info = self.types.info(system, at)?;
            let pointer = info.shape == Shape::Ptr
                || info.shape == Shape::Own
                || info.shape == Shape::Lease
                || info.shape == Shape::Cap;
            if pointer
                && info.mode < ATOM
                && let Some((mode, t)) = self.wrapped(system, info.element)?
                && mode == want
            {
                return Ok(t);
            }
        }
        let what: &[u8] = if volatile {
            b"` needs a volatile: a place of type (volatile T) or a (ptr (volatile T))"
        } else {
            b"` needs an atom: a place of type (atom T) or a (ptr (atom T))"
        };
        self.type_error(system, nodes, report, b"E005", a, &[b"`", h, what])?;
        Ok(UNKNOWN)
    }

    pub(crate) fn copied_whole(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        ty: Ty,
        report: &mut Report,
    ) -> Result<bool, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL || ty == NEVER {
            return Ok(false);
        }
        if self.types.info(system, ty)?.mode >= ATOM || !self.types.holds_shared(system, ty)? {
            return Ok(false);
        }
        let node = nodes.get(system, index)?;
        let place = if node.kind == Kind::Symbol {
            true
        } else if node.kind == Kind::List && node.first != NO_NODE {
            let head = nodes.get(system, node.first)?;
            nodes.is(system, &head, b"field")?
                || nodes.is(system, &head, b"index")?
                || nodes.is(system, &head, b"deref")?
        } else {
            false
        };
        if !place {
            return Ok(false);
        }
        self.type_error(
            system,
            nodes,
            report,
            b"E005",
            index,
            &[b"this holds an atom or a volatile, which is shared and never copied, passed or set! whole; use its fields, or pass (lease read T)"],
        )?;
        Ok(true)
    }

    fn go_indirect_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let e = nodes.get(system, node.first)?.next;
        if node.children != 2 {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                node.first,
                &[b"the shape is (go-indirect LABEL); a label value comes from (label-address TAG)"],
            )?;
            self.type_from(system, nodes, e, report)?;
            return Ok(NEVER);
        }
        let have = self.type_of(system, nodes, e, report)?;
        self.expect(system, nodes, e, have, LABEL, report)?;
        let mut stack = [NO_NODE; DEPTH];
        let count = self
            .tagbodies(system, nodes, 0, node.first, &mut stack, 0)?
            .unwrap_or(0);
        let what: &[u8] = if count == 0 {
            b"go-indirect must be inside a tagbody"
        } else if !self.takes_label(system, nodes, 0, NO_NODE, 0)? {
            b"go-indirect needs a (label-address TAG) in its function"
        } else if self.takes_label(system, nodes, 0, stack[count - 1], 0)? {
            b"go-indirect must be directly inside the tagbody holding every tag whose label-address is taken"
        } else {
            return Ok(NEVER);
        };
        self.type_error(system, nodes, report, b"E005", node.first, &[what])?;
        Ok(NEVER)
    }

    fn label_address_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let tag = nodes.get(system, node.first)?.next;
        if node.children != 2 || nodes.get(system, tag)?.kind != Kind::Symbol {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                node.first,
                &[b"the shape is (label-address TAG)"],
            )?;
            return Ok(LABEL);
        }
        let mut name = [0u8; NAME_BYTES];
        let tag_node = nodes.get(system, tag)?;
        let n = text(system, nodes, &tag_node, &mut name)?;
        let mut stack = [NO_NODE; DEPTH];
        let count = self
            .tagbodies(system, nodes, 0, node.first, &mut stack, 0)?
            .unwrap_or(0);
        let mut i = 0;
        while i < count {
            if self.tag_of(system, nodes, stack[i], &name[..n])? {
                return Ok(LABEL);
            }
            i += 1;
        }
        self.type_error(
            system,
            nodes,
            report,
            b"E005",
            tag,
            &[
                b"`",
                &name[..n],
                b"` is not a tag of a tagbody around this label-address",
            ],
        )?;
        Ok(LABEL)
    }

    pub(crate) fn memory_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        h: &[u8],
        report: &mut Report,
    ) -> Result<Ty, Error> {
        match h {
            b"go-indirect" => self.go_indirect_type(system, nodes, node, report),
            b"label-address" => self.label_address_type(system, nodes, node, report),
            b"offsetof" => self.offsetof_type(system, nodes, node, report),
            b"asm" => self.asm_type(system, nodes, node, report),
            _ => self.atom_form_type(system, nodes, node, h, report),
        }
    }

    pub(crate) fn no_label(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        ty: Ty,
        report: &mut Report,
    ) -> Result<bool, Error> {
        if !self.types.holds_label(system, ty)? {
            return Ok(false);
        }
        self.type_error(
            system,
            nodes,
            report,
            b"E005",
            index,
            &[b"a label value never leaves its function: it may be held only in locals and their arrays and tuples"],
        )?;
        Ok(true)
    }

    pub(crate) fn not_loaded(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        report: &mut Report,
    ) -> Result<bool, Error> {
        let n = nodes.get(system, index)?;
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(false);
        }
        let head = nodes.get(system, n.first)?;
        if head.next == NO_NODE || !nodes.is(system, &head, b"deref")? {
            return Ok(false);
        }
        let operand = self.leases.type_at(system, head.next)?;
        if self.wrapped(system, operand)?.is_none() {
            return Ok(false);
        }
        self.type_error(
            system,
            nodes,
            report,
            b"E005",
            index,
            &[b"(deref a) of an atom or volatile is its value, not a place; change it with its forms, or point at a itself"],
        )?;
        Ok(true)
    }

    fn offsetof_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let t = nodes.get(system, node.first)?.next;
        let name_index = if t == NO_NODE {
            NO_NODE
        } else {
            nodes.get(system, t)?.next
        };
        if name_index == NO_NODE || nodes.get(system, name_index)?.next != NO_NODE {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                node.first,
                &[b"the shape is (offsetof TYPE FIELD)"],
            )?;
            return Ok(USIZE);
        }
        let ty = self.read_type(system, nodes, t, report)?;
        if ty == UNKNOWN {
            return Ok(USIZE);
        }
        let mut rt = [0u8; 512];
        let rn = self.types.text(system, ty, &mut rt)?.min(512);
        let shape = self.types.info(system, ty)?.shape;
        if shape != Shape::Record && shape != Shape::Union && shape != Shape::Tuple {
            self.type_error(
                system,
                nodes,
                report,
                b"E005",
                t,
                &[
                    b"offsetof needs a record, union or tuple type, not `",
                    &rt[..rn],
                    b"`",
                ],
            )?;
            return Ok(USIZE);
        }
        let name_node = nodes.get(system, name_index)?;
        let mut nt = [0u8; NAME_BYTES];
        let n = text(system, nodes, &name_node, &mut nt)?;
        match self.types.select(system, ty, &nt[..n])? {
            Some((_, f)) if f.bitfield => {
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    name_index,
                    &[
                        b"`",
                        &nt[..n],
                        b"` is a bit-field, which has no byte offset",
                    ],
                )?;
            }
            Some(_) => {}
            None => {
                let what: &[u8] = if shape == Shape::Tuple {
                    b"` has no element `"
                } else {
                    b"` has no field `"
                };
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    name_index,
                    &[b"`", &rt[..rn], what, &nt[..n], b"`"],
                )?;
            }
        }
        Ok(USIZE)
    }

    pub(crate) fn passes_shared(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        ty: Ty,
        report: &mut Report,
    ) -> Result<bool, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL || ty == NEVER {
            return Ok(false);
        }
        let mode = self.types.info(system, ty)?.mode;
        let what: &[u8] = if mode == ATOM {
            b"an atom is shared, never passed or returned: take (lease read (atom T))"
        } else if mode != VOLATILE && self.types.holds_shared(system, ty)? {
            b"this type holds an atom or a volatile, which is never passed or returned whole: pass (lease read T)"
        } else {
            return Ok(false);
        };
        self.type_error(system, nodes, report, b"E005", index, &[what])?;
        Ok(true)
    }

    pub(crate) fn renamed(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        h: &[u8],
        at: u32,
        report: &mut Report,
    ) -> Result<bool, Error> {
        if let Some(new) = crate::shape::forms::renamed(h) {
            let m = crate::shape::forms::renamed_message(h, new);
            self.type_error(system, nodes, report, b"E002", at, &[m.get()])?;
            return Ok(true);
        }
        let mut i = 0;
        while i < RENAMED.len() {
            if RENAMED[i].0 == h {
                let now = RENAMED[i].1;
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E002",
                    at,
                    &[b"`", h, b"` is now ", now],
                )?;
                return Ok(true);
            }
            i += 1;
        }
        Ok(false)
    }

    fn swap_function(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        f: u32,
        t: Ty,
        h: &[u8],
        report: &mut Report,
    ) -> Result<(), Error> {
        let fnode = nodes.get(system, f)?;
        let xs = fnode.next;
        let mut name = [0u8; NAME_BYTES];
        let n = if fnode.kind == Kind::Symbol {
            text(system, nodes, &fnode, &mut name)?
        } else {
            0
        };
        let fname = &name[..n];
        let mut given = 0;
        let mut at = xs;
        while at != NO_NODE {
            given += 1;
            at = nodes.get(system, at)?.next;
        }
        let function = if n == 0 || self.typed.ty(fname).is_some() {
            None
        } else {
            match self.declarations.value(system, fname) {
                Ok(Some(v)) if v.function => Some(v),
                Ok(_) => None,
                Err(e) => return Err(Error::Window(e)),
            }
        };
        if let Some(v) = function {
            if let Some(facts) = self.facts.as_mut() {
                facts.calls(system, &fnode, fname)?;
                facts.reference(system, &fnode, fname, b"function", 0)?;
            }
            if v.params != given + 1 {
                let mut k = crate::types::key::Key::new();
                k.number(v.params as u128, false);
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    f,
                    &[
                        b"`",
                        fname,
                        b"` takes ",
                        k.get(),
                        b" arguments; `",
                        h,
                        b"` passes the old value and its own",
                    ],
                )?;
                self.type_from(system, nodes, xs, report)?;
                return Ok(());
            }
            let first = self.types.field(system, v.first)?.ty;
            if t != UNKNOWN && first != t {
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    f,
                    &[
                        b"`",
                        fname,
                        b"`'s first parameter is not of the atom's type",
                    ],
                )?;
            }
            if t != UNKNOWN && v.ty != t {
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    f,
                    &[b"`", fname, b"` must give a value of the atom's type"],
                )?;
            }
            let mut at = xs;
            let mut i = 1;
            while at != NO_NODE {
                let have = self.type_of(system, nodes, at, report)?;
                let want = self.types.field(system, v.first + i)?.ty;
                self.expect(system, nodes, at, have, want, report)?;
                i += 1;
                at = nodes.get(system, at)?.next;
            }
            return Ok(());
        }
        let mut family = 0;
        while family < n && fname[family] != b'.' {
            family += 1;
        }
        let operator = n > 0
            && self.forms.expression(fname).is_some()
            && (one_of(&fname[..family], &ARITHMETIC) || fname == b"not")
            && !one_of(&fname[..family], &COMPARE);
        if !operator && n > 0 && self.renamed(system, nodes, fname, f, report)? {
            self.type_from(system, nodes, xs, report)?;
            return Ok(());
        }
        if !operator {
            self.type_error(
                system,
                nodes,
                report,
                b"E005",
                f,
                &[
                    b"`",
                    h,
                    b"` takes a function or an arithmetic operator such as add.wrap",
                ],
            )?;
            self.type_from(system, nodes, xs, report)?;
            return Ok(());
        }
        let fam = &fname[..family];
        let shift = fam == b"shl" || fam == b"shr" || fam == b"sar";
        let want = if fname == b"not" { 0 } else { 1 };
        if given != want {
            let shape: &[u8] = if want == 0 {
                b"` with `not` takes no X: (not old)"
            } else {
                b"` with an operator takes one X: (OP old x)"
            };
            self.type_error(system, nodes, report, b"E002", f, &[b"`", h, shape])?;
            self.type_from(system, nodes, xs, report)?;
            return Ok(());
        }
        if t != UNKNOWN {
            self.operand(system, nodes, f, t, fam, report)?;
        }
        let mut at = xs;
        while at != NO_NODE {
            let have = self.type_of(system, nodes, at, report)?;
            if shift {
                self.operand(system, nodes, at, have, &fname[..family], report)?;
            } else {
                self.expect(system, nodes, at, have, t, report)?;
            }
            at = nodes.get(system, at)?.next;
        }
        Ok(())
    }

    fn tag_of(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        body: u32,
        name: &[u8],
    ) -> Result<bool, Error> {
        let b = nodes.get(system, body)?;
        let mut at = nodes.get(system, b.first)?.next;
        while at != NO_NODE {
            let item = nodes.get(system, at)?;
            if item.kind == Kind::Symbol && nodes.is(system, &item, name)? {
                return Ok(true);
            }
            at = item.next;
        }
        Ok(false)
    }

    fn tagbodies(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
        target: u32,
        stack: &mut [u32; DEPTH],
        depth: usize,
    ) -> Result<Option<usize>, Error> {
        if at == target {
            return Ok(Some(depth));
        }
        let n = nodes.get(system, at)?;
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(None);
        }
        let head = nodes.get(system, n.first)?;
        let mut d = depth;
        if head.kind == Kind::Symbol && nodes.is(system, &head, b"tagbody")? && d < DEPTH {
            stack[d] = at;
            d += 1;
        }
        let mut c = n.first;
        while c != NO_NODE {
            if let Some(k) = self.tagbodies(system, nodes, c, target, stack, d)? {
                return Ok(Some(k));
            }
            c = nodes.get(system, c)?.next;
        }
        Ok(None)
    }

    fn takes_label(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
        body: u32,
        depth: usize,
    ) -> Result<bool, Error> {
        let n = nodes.get(system, at)?;
        if n.kind != Kind::List || n.first == NO_NODE || depth == DEPTH {
            return Ok(false);
        }
        let head = nodes.get(system, n.first)?;
        if head.kind == Kind::Symbol
            && nodes.is(system, &head, b"label-address")?
            && head.next != NO_NODE
        {
            if body == NO_NODE {
                return Ok(true);
            }
            let tag = nodes.get(system, head.next)?;
            let mut name = [0u8; NAME_BYTES];
            let l = text(system, nodes, &tag, &mut name)?;
            return Ok(!self.tag_of(system, nodes, body, &name[..l])?);
        }
        let mut c = n.first;
        while c != NO_NODE {
            if self.takes_label(system, nodes, c, body, depth + 1)? {
                return Ok(true);
            }
            c = nodes.get(system, c)?.next;
        }
        Ok(false)
    }

    pub(crate) fn wrapped(
        &mut self,
        system: &mut System,
        ty: Ty,
    ) -> Result<Option<(u8, Ty)>, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL {
            return Ok(None);
        }
        let info = self.types.info(system, ty)?;
        if info.mode == ATOM || info.mode == VOLATILE {
            return Ok(Some((info.mode, info.element)));
        }
        Ok(None)
    }
}
