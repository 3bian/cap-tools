// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::analyze::analyze::{Check, text};
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{Shape, UNKNOWN};
use crate::types::types::Parsed;

use super::NONE;

pub(crate) const COUNT: u32 = 4;
pub(crate) const WRITES: u32 = 2;

struct Element {
    whole: u32,
    fields_of: u32,
    written: u64,
    member: Option<(u32, u32)>,
    member_length: u128,
}

impl Check {
    pub(crate) fn amount(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<u128>, Error> {
        let index = bare(system, nodes, index)?;
        let n = nodes.get(system, index)?;
        if n.kind == Kind::Integer {
            return Ok(if n.negative { None } else { Some(n.value) });
        }
        if n.kind == Kind::Symbol {
            let mut t = [0u8; NAME_BYTES];
            let tl = crate::analyze::analyze::text(system, nodes, &n, &mut t)?;
            if self.typed.ty(&t[..tl]).is_some() {
                return Ok(None);
            }
            return Ok(match self.types.constant(system, &t[..tl])? {
                Some(v) => Some(v as u128),
                None => None,
            });
        }
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(None);
        }
        let mut h = [0u8; NAME_BYTES];
        let l = head(system, nodes, index, &mut h)?;
        let h = &h[..l];
        let a = nodes.get(system, n.first)?.next;
        if h == b"sizeof" && n.children == 2 {
            return Ok(match self.types.parse(system, nodes, a)? {
                Parsed::Type(t) => Some(self.types.info(system, t)?.size as u128),
                _ => None,
            });
        }
        let product = h == b"mul" || h.starts_with(b"mul.");
        let sum = h == b"add" || h.starts_with(b"add.");
        let difference = h == b"sub" || h.starts_with(b"sub.");
        let shift = h == b"shl" || h.starts_with(b"shl.");
        let quotient = h == b"div" || h.starts_with(b"div.");
        let remainder = h == b"rem" || h.starts_with(b"rem.");
        let right = h == b"shr" || h.starts_with(b"shr.");
        let bit_or = h == b"or";
        let bit_and = h == b"and";
        let bit_xor = h == b"xor";
        if (product
            || sum
            || difference
            || shift
            || quotient
            || remainder
            || right
            || bit_or
            || bit_and
            || bit_xor)
            && n.children == 3
        {
            let x = self.amount(system, nodes, a)?;
            let y = self.amount(system, nodes, n.last)?;
            return Ok(match (x, y) {
                (Some(x), Some(y)) if product => x.checked_mul(y),
                (Some(x), Some(y)) if quotient => x.checked_div(y),
                (Some(x), Some(y)) if remainder => x.checked_rem(y),
                (Some(x), Some(y)) if right && y < 128 => Some(x >> y),
                (Some(_), Some(_)) if right => None,
                (Some(x), Some(y)) if difference => x.checked_sub(y),
                (Some(x), Some(y)) if shift && y < 128 => x.checked_mul(1u128 << y),
                (Some(_), Some(_)) if shift => None,
                (Some(x), Some(y)) if bit_or => Some(x | y),
                (Some(x), Some(y)) if bit_and => Some(x & y),
                (Some(x), Some(y)) if bit_xor => Some(x ^ y),
                (Some(x), Some(y)) => x.checked_add(y),
                _ => None,
            });
        }
        Ok(None)
    }

    fn array_start(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Error> {
        let index = bare(system, nodes, index)?;
        let mut h = [0u8; NAME_BYTES];
        let l = head(system, nodes, index, &mut h)?;
        if &h[..l] != b"addr-of" {
            return Ok(NONE);
        }
        let n = nodes.get(system, index)?;
        let mut at = n.last;
        let l = head(system, nodes, at, &mut h)?;
        let indexed = &h[..l] == b"index";
        if indexed {
            let x = nodes.get(system, at)?;
            let base = nodes.get(system, x.first)?.next;
            if x.children != 3 || self.amount(system, nodes, x.last)? != Some(0) {
                return Ok(NONE);
            }
            at = base;
        }
        let v = nodes.get(system, at)?;
        if v.kind != Kind::Symbol {
            return Ok(NONE);
        }
        let mut t = [0u8; NAME_BYTES];
        let tl = text(system, nodes, &v, &mut t)?;
        let local = self.leases.find(system, &t[..tl])?;
        if local == NONE {
            return Ok(NONE);
        }
        let ty = self.leases.local_type(system, local)?;
        if indexed && self.shape(system, ty)? != Some(Shape::Array) {
            return Ok(NONE);
        }
        Ok(local)
    }

    fn contract_amount(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        first: u64,
        k: usize,
        call: u32,
    ) -> Result<Option<u128>, Error> {
        let f = self.types.field(system, first + k as u64)?;
        let p = ((f.width >> 8) & 0xff) as usize;
        let mut amount = if p == 0 {
            Some((f.width >> 16) as u128)
        } else {
            let a = argument(system, nodes, call, p - 1)?;
            if a == NO_NODE {
                None
            } else {
                self.amount(system, nodes, a)?
            }
        };
        if f.width & COUNT != 0 {
            let info = self.types.info(system, f.ty)?;
            let unit = if info.shape == Shape::Ptr {
                self.types.info(system, info.element)?.size as u128
            } else {
                0
            };
            amount = match amount {
                Some(a) => a.checked_mul(unit),
                None => None,
            };
        }
        Ok(amount)
    }

    pub(super) fn contract_covers(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        first: u64,
        k: usize,
        call: u32,
        root: u32,
    ) -> Result<bool, Error> {
        if self.types.field(system, first + k as u64)?.width & WRITES == 0 {
            return Ok(false);
        }
        let amount = self.contract_amount(system, nodes, first, k, call)?;
        let ty = self.leases.local_type(system, root)?;
        Ok(match (amount, self.pointee_size(system, ty)?) {
            (Some(a), Some(size)) => a >= size,
            _ => false,
        })
    }

    pub(super) fn contract_fill(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        first: u64,
        k: usize,
        call: u32,
    ) -> Result<u32, Error> {
        let f = self.types.field(system, first + k as u64)?;
        if f.width & WRITES == 0 {
            return Ok(NONE);
        }
        let arg = argument(system, nodes, call, k)?;
        if arg == NO_NODE {
            return Ok(NONE);
        }
        let local = self.array_start(system, nodes, arg)?;
        if local == NONE {
            return Ok(NONE);
        }
        let amount = self.contract_amount(system, nodes, first, k, call)?;
        let ty = self.leases.local_type(system, local)?;
        let size = self.types.info(system, ty)?.size as u128;
        Ok(match amount {
            Some(a) if a >= size => local,
            _ => NONE,
        })
    }

    pub(super) fn counted_fill(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<(u32, u32)>, Error> {
        let node = nodes.get(system, index)?;
        let test = nodes.get(system, node.first)?.next;
        if test == NO_NODE {
            return Ok(None);
        }
        let mut h = [0u8; NAME_BYTES];
        let hl = head(system, nodes, test, &mut h)?;
        let t = nodes.get(system, test)?;
        if t.children != 3 {
            return Ok(None);
        }
        let a = nodes.get(system, t.first)?.next;
        let b = t.last;
        let (var, bound, extra) = match &h[..hl] {
            b"lt" | b"ne" => (a, b, 0),
            b"le" => (a, b, 1),
            b"gt" => (b, a, 0),
            b"ge" => (b, a, 1),
            _ => return Ok(None),
        };
        let vn = nodes.get(system, var)?;
        if vn.kind != Kind::Symbol {
            return Ok(None);
        }
        let mut iw = [0u8; NAME_BYTES];
        let il = text(system, nodes, &vn, &mut iw)?;
        let i = &iw[..il];
        let count = match self.amount(system, nodes, bound)? {
            Some(n) => n + extra,
            None => return Ok(None),
        };
        if !self.starts_at_zero(system, nodes, index, i)? {
            return Ok(None);
        }
        let mut last = NO_NODE;
        let mut at = t.next;
        while at != NO_NODE {
            let l = head(system, nodes, at, &mut h)?;
            if &h[..l] != b"loc" {
                last = at;
            }
            at = nodes.get(system, at)?.next;
        }
        if last == NO_NODE || !self.is_step(system, nodes, last, i)? {
            return Ok(None);
        }
        if !self.plain(system, nodes, test, i, last)? {
            return Ok(None);
        }
        let mut at = t.next;
        while at != NO_NODE {
            if !self.plain(system, nodes, at, i, last)? {
                return Ok(None);
            }
            at = nodes.get(system, at)?.next;
        }
        let mut w = Element {
            whole: NONE,
            fields_of: NONE,
            written: 0,
            member: None,
            member_length: 0,
        };
        let mut at = t.next;
        while at != last && at != NO_NODE {
            self.top_write(system, nodes, at, i, &mut w)?;
            at = nodes.get(system, at)?.next;
        }
        let local = if w.whole != NONE {
            w.whole
        } else if w.fields_of != NONE {
            let ty = self.leases.local_type(system, w.fields_of)?;
            let element = self.types.info(system, ty)?.element;
            let record = self.types.info(system, element)?;
            let all = if record.fields >= 64 {
                u64::MAX
            } else {
                (1u64 << record.fields) - 1
            };
            if record.shape == Shape::Record && record.fields > 0 && w.written == all {
                w.fields_of
            } else {
                NONE
            }
        } else {
            NONE
        };
        if local == NONE {
            return Ok(match w.member {
                Some(run) if count >= w.member_length => Some(run),
                _ => None,
            });
        }
        let ty = self.leases.local_type(system, local)?;
        let info = self.types.info(system, ty)?;
        if info.shape == Shape::Array && count >= info.count as u128 {
            return Ok(Some((local, 1)));
        }
        Ok(None)
    }

    fn is_step(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        i: &[u8],
    ) -> Result<bool, Error> {
        let mut h = [0u8; NAME_BYTES];
        let l = head(system, nodes, index, &mut h)?;
        let s = nodes.get(system, index)?;
        if &h[..l] != b"set!" || s.children != 3 {
            return Ok(false);
        }
        let target = nodes.get(system, s.first)?.next;
        if !is_name(system, nodes, target, i)? {
            return Ok(false);
        }
        let value = bare(system, nodes, s.last)?;
        let l = head(system, nodes, value, &mut h)?;
        let v = nodes.get(system, value)?;
        if !(&h[..l] == b"add" || h[..l].starts_with(b"add.")) || v.children != 3 {
            return Ok(false);
        }
        let x = nodes.get(system, v.first)?.next;
        let y = v.last;
        Ok(
            (is_name(system, nodes, x, i)? && self.amount(system, nodes, y)? == Some(1))
                || (is_name(system, nodes, y, i)? && self.amount(system, nodes, x)? == Some(1)),
        )
    }

    pub(crate) fn mark_writes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        attrs: u32,
        fields: &mut [crate::types::info::Field],
    ) -> Result<(), Error> {
        if attrs == NO_NODE || !crate::shape::shape::is_map(&nodes.get(system, attrs)?) {
            return Ok(());
        }
        let list = match crate::shape::shape::get(system, nodes, attrs, b":writes")? {
            Some(v) => v,
            None => return Ok(()),
        };
        let mut at = nodes.get(system, list)?.first;
        while at != NO_NODE {
            let amount = nodes.get(system, at)?.next;
            if amount == NO_NODE {
                break;
            }
            let mut name = [0u8; NAME_BYTES];
            let nn = nodes.get(system, at)?;
            let nl = text(system, nodes, &nn, &mut name)?;
            let mut h = [0u8; NAME_BYTES];
            let hl = head(system, nodes, amount, &mut h)?;
            let a = nodes.get(system, amount)?;
            if (&h[..hl] == b"bytes" || &h[..hl] == b"count") && a.children == 2 {
                let e = nodes.get(system, a.last)?;
                let mut by = None;
                let mut constant = None;
                if e.kind == Kind::Symbol {
                    let mut t = [0u8; NAME_BYTES];
                    let tl = text(system, nodes, &e, &mut t)?;
                    let mut k = 0;
                    while k < fields.len() {
                        if fields[k].name == self.types.find_word(system, &t[..tl])? {
                            by = Some(k);
                        }
                        k += 1;
                    }
                } else {
                    constant = self.amount(system, nodes, a.last)?;
                }
                let mut k = 0;
                while k < fields.len() {
                    if fields[k].name == self.types.find_word(system, &name[..nl])?
                        && (by.is_some() || constant.is_some())
                    {
                        let c = match constant {
                            Some(c) => c as u64,
                            None => 0,
                        };
                        fields[k].width |= writes_width(&h[..hl] == b"count", by, c);
                    }
                    k += 1;
                }
            }
            at = nodes.get(system, amount)?.next;
        }
        Ok(())
    }

    fn member_write(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        base: u32,
        w: &mut Element,
    ) -> Result<(), Error> {
        let mut h = [0u8; NAME_BYTES];
        let l = head(system, nodes, base, &mut h)?;
        let f = nodes.get(system, base)?;
        if &h[..l] != b"field" || f.children != 3 {
            return Ok(());
        }
        let d = nodes.get(system, f.first)?.next;
        let dl = head(system, nodes, d, &mut h)?;
        let dn = nodes.get(system, d)?;
        if &h[..dl] != b"deref" || dn.children != 2 {
            return Ok(());
        }
        let p = nodes.get(system, dn.last)?;
        let name = nodes.get(system, f.last)?;
        if p.kind != Kind::Symbol || name.kind != Kind::Symbol {
            return Ok(());
        }
        let mut pw = [0u8; NAME_BYTES];
        let pl = text(system, nodes, &p, &mut pw)?;
        let root = self.leases.find(system, &pw[..pl])?;
        if root == NONE {
            return Ok(());
        }
        let pointer = self.leases.local_type(system, root)?;
        if pointer == UNKNOWN {
            return Ok(());
        }
        let pointee = self.types.info(system, pointer)?.element;
        let mut fw = [0u8; NAME_BYTES];
        let fl = text(system, nodes, &name, &mut fw)?;
        let (k, field) = match self.types.select(system, pointee, &fw[..fl])? {
            Some(s) => s,
            None => return Ok(()),
        };
        let array = self.types.info(system, field.ty)?;
        if array.shape != Shape::Array {
            return Ok(());
        }
        let run = self
            .leases
            .pointee_field_run(system, &mut self.types, root, pointee, k)?;
        if run.is_some() {
            w.member = run;
            w.member_length = array.count as u128;
        }
        Ok(())
    }

    pub(super) fn parameter_covers(
        &mut self,
        system: &mut System,
        first: u64,
        k: usize,
        root: u32,
    ) -> Result<bool, Error> {
        let param = self.types.field(system, first + k as u64)?.ty;
        let ty = self.leases.local_type(system, root)?;
        Ok(
            match (
                self.pointee_size(system, param)?,
                self.pointee_size(system, ty)?,
            ) {
                (Some(p), Some(r)) => p >= r,
                _ => false,
            },
        )
    }

    fn plain(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        i: &[u8],
        step: u32,
    ) -> Result<bool, Error> {
        let n = nodes.get(system, index)?;
        if n.kind != Kind::List {
            return Ok(true);
        }
        let mut h = [0u8; NAME_BYTES];
        let l = head(system, nodes, index, &mut h)?;
        match &h[..l] {
            b"break" | b"continue" | b"return" | b"go" | b"go-indirect" | b"tagbody" | b"asm" => {
                return Ok(false);
            }
            b"set!" if index != step => {
                let target = nodes.get(system, n.first)?.next;
                if is_name(system, nodes, target, i)? {
                    return Ok(false);
                }
            }
            b"addr-of" | b"borrow" | b"borrow-mut" if is_name(system, nodes, n.last, i)? => {
                return Ok(false);
            }
            _ => {}
        }
        let mut at = n.first;
        while at != NO_NODE {
            if !self.plain(system, nodes, at, i, step)? {
                return Ok(false);
            }
            at = nodes.get(system, at)?.next;
        }
        Ok(true)
    }

    fn pointee_size(
        &mut self,
        system: &mut System,
        ty: crate::types::info::Ty,
    ) -> Result<Option<u128>, Error> {
        if ty == crate::types::info::UNKNOWN {
            return Ok(None);
        }
        let element = self.types.info(system, ty)?.element;
        if element == crate::types::info::UNKNOWN {
            return Ok(None);
        }
        Ok(Some(self.types.info(system, element)?.size as u128))
    }

    fn starts_at_zero(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        i: &[u8],
    ) -> Result<bool, Error> {
        let node = nodes.get(system, index)?;
        if node.parent == NO_NODE {
            return Ok(false);
        }
        let parent = nodes.get(system, node.parent)?;
        let mut h = [0u8; NAME_BYTES];
        let pl = head(system, nodes, node.parent, &mut h)?;
        let opens_let = &h[..pl] == b"let";
        let mut before = NO_NODE;
        let mut at = parent.first;
        while at != NO_NODE && at != index {
            let l = head(system, nodes, at, &mut h)?;
            if &h[..l] != b"loc" {
                before = at;
            }
            at = nodes.get(system, at)?.next;
        }
        if before == NO_NODE {
            return Ok(false);
        }
        let b = nodes.get(system, before)?;
        if opens_let && b.kind == Kind::List && crate::shape::shape::is_vector(&b) {
            let mut at = b.first;
            while at != NO_NODE {
                let value = nodes.get(system, at)?.next;
                if value == NO_NODE {
                    return Ok(false);
                }
                let (name, mutable) = crate::shape::shape::binding_name(system, nodes, at)?;
                if is_name(system, nodes, name, i)? {
                    return Ok(mutable && self.amount(system, nodes, value)? == Some(0));
                }
                at = nodes.get(system, value)?.next;
            }
            return Ok(false);
        }
        let l = head(system, nodes, before, &mut h)?;
        if &h[..l] == b"set!" && b.children == 3 {
            let target = nodes.get(system, b.first)?.next;
            return Ok(is_name(system, nodes, target, i)?
                && self.amount(system, nodes, b.last)? == Some(0));
        }
        Ok(false)
    }

    fn top_write(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        i: &[u8],
        w: &mut Element,
    ) -> Result<(), Error> {
        let mut h = [0u8; NAME_BYTES];
        let l = head(system, nodes, index, &mut h)?;
        let n = nodes.get(system, index)?;
        if &h[..l] == b"begin" {
            let mut at = nodes.get(system, n.first)?.next;
            while at != NO_NODE {
                self.top_write(system, nodes, at, i, w)?;
                at = nodes.get(system, at)?.next;
            }
            return Ok(());
        }
        if &h[..l] != b"set!" || n.children != 3 {
            return Ok(());
        }
        let mut target = nodes.get(system, n.first)?.next;
        let mut name = [0u8; NAME_BYTES];
        let mut nl = 0;
        let fl = head(system, nodes, target, &mut h)?;
        if &h[..fl] == b"field" {
            let f = nodes.get(system, target)?;
            if f.children != 3 {
                return Ok(());
            }
            let fname = nodes.get(system, f.last)?;
            if fname.kind != Kind::Symbol {
                return Ok(());
            }
            nl = text(system, nodes, &fname, &mut name)?.min(NAME_BYTES);
            target = nodes.get(system, f.first)?.next;
        }
        let tl = head(system, nodes, target, &mut h)?;
        let t = nodes.get(system, target)?;
        if &h[..tl] != b"index" || t.children != 3 || !is_name(system, nodes, t.last, i)? {
            return Ok(());
        }
        let base = nodes.get(system, t.first)?.next;
        let v = nodes.get(system, base)?;
        if v.kind != Kind::Symbol {
            if nl == 0 && w.member.is_none() {
                self.member_write(system, nodes, base, w)?;
            }
            return Ok(());
        }
        let mut wn = [0u8; NAME_BYTES];
        let wl = text(system, nodes, &v, &mut wn)?;
        let local = self.leases.find(system, &wn[..wl])?;
        if local == NONE {
            return Ok(());
        }
        if nl == 0 {
            if w.whole == NONE {
                w.whole = local;
            }
            return Ok(());
        }
        if w.fields_of == NONE {
            w.fields_of = local;
        } else if w.fields_of != local {
            return Ok(());
        }
        let ty = self.leases.local_type(system, local)?;
        let array = self.types.info(system, ty)?;
        if array.shape != Shape::Array {
            return Ok(());
        }
        let record = self.types.info(system, array.element)?;
        if record.shape != Shape::Record || record.fields > 64 {
            return Ok(());
        }
        let field = if name[0] == b':' {
            &name[1..nl]
        } else {
            &name[..nl]
        };
        let mut k = 0;
        while k < record.fields as u64 {
            let f = self.types.field(system, record.first + k)?;
            if f.name == self.types.find_word(system, field)? {
                w.written |= 1u64 << k;
            }
            k += 1;
        }
        Ok(())
    }
}

fn argument(system: &mut System, nodes: &mut Nodes, call: u32, k: usize) -> Result<u32, Error> {
    let c = nodes.get(system, call)?;
    let mut at = nodes.get(system, c.first)?.next;
    let mut i = 0;
    while at != NO_NODE && i < k {
        at = nodes.get(system, at)?.next;
        i += 1;
    }
    Ok(at)
}

pub(super) fn bare(system: &mut System, nodes: &mut Nodes, mut index: u32) -> Result<u32, Error> {
    let mut h = [0u8; NAME_BYTES];
    loop {
        let l = head(system, nodes, index, &mut h)?;
        let n = nodes.get(system, index)?;
        if (&h[..l] == b"the" || &h[..l] == b"cast") && n.children == 3 {
            index = n.last;
        } else {
            return Ok(index);
        }
    }
}

pub(super) fn head(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
    out: &mut [u8; NAME_BYTES],
) -> Result<usize, Error> {
    let n = nodes.get(system, index)?;
    if n.kind != Kind::List || n.first == NO_NODE {
        return Ok(0);
    }
    let h = nodes.get(system, n.first)?;
    if h.kind != Kind::Symbol {
        return Ok(0);
    }
    text(system, nodes, &h, out)
}

pub(super) fn is_name(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
    name: &[u8],
) -> Result<bool, Error> {
    if index == NO_NODE {
        return Ok(false);
    }
    let n = nodes.get(system, index)?;
    if n.kind != Kind::Symbol {
        return Ok(false);
    }
    let mut t = [0u8; NAME_BYTES];
    let l = text(system, nodes, &n, &mut t)?;
    Ok(&t[..l] == name)
}

pub(crate) fn writes_width(count: bool, p: Option<usize>, c: u64) -> u32 {
    let unit = if count { COUNT } else { 0 };
    match p {
        Some(k) => WRITES | unit | (((k as u32 + 1) & 0xff) << 8),
        None => WRITES | unit | ((c.min(0xffff) as u32) << 16),
    }
}
