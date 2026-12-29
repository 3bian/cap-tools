// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::text::number::align_up;

use crate::macroexpand::macroexpand::Fault;
use crate::shape::shape::NAME_BYTES;

use super::info::{Field, Info, MARKER_AUTO, MARKER_NO, MARKER_YES, Shape, Ty};
use super::types::{FROM, Parsed, REGIONS, Types, UNIT, bad, label_escapes, tag_bytes, text};

struct Attributes {
    packed: u64,
    align: u64,
    send: u8,
    sync: u8,
}

impl Types {
    pub fn alias(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        form: u32,
    ) -> Result<Option<Fault>, Error> {
        let root = nodes.get(system, form)?;
        let name = nodes.get(system, root.first)?.next;
        let n = nodes.get(system, name)?;
        let mut t = [0u8; NAME_BYTES];
        let l = text(system, nodes, &n, &mut t)?;
        if Types::is_built_in(&t[..l]) {
            return Ok(fault(bad(
                b"E006",
                name,
                &[b"`", &t[..l], b"` is a built-in type"],
            )));
        }
        let ty = match self.parse(system, nodes, n.next)? {
            Parsed::Type(t) => t,
            Parsed::Bad(f) => return Ok(Some(f)),
        };
        self.set_user(system, &t[..l], ty)?;
        Ok(None)
    }

    fn attributes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        out: &mut Attributes,
    ) -> Result<Option<Fault>, Error> {
        let attrs = nodes.get(system, index)?;
        let mut at = attrs.first;
        while at != NO_NODE {
            let key = nodes.get(system, at)?;
            if key.next != NO_NODE {
                let value = nodes.get(system, key.next)?;
                let packed = nodes.is(system, &key, b":packed")?;
                if packed && value.kind == Kind::Boolean {
                    if value.value != 0 {
                        out.packed = 1;
                    }
                } else if packed || nodes.is(system, &key, b":align")? {
                    if value.kind != Kind::Integer
                        || value.negative
                        || !power_of_two(value.value)
                        || value.value > 4096
                    {
                        return Ok(fault(bad(
                            b"E006",
                            key.next,
                            &[b"an alignment is a power of two from 1 to 4096"],
                        )));
                    }
                    if packed {
                        out.packed = value.value as u64;
                    } else {
                        out.align = value.value as u64;
                    }
                } else if nodes.is(system, &key, b":send")? {
                    if nodes.is(system, &value, b"true")? {
                        out.send = MARKER_YES;
                    } else if nodes.is(system, &value, b"false")? {
                        out.send = MARKER_NO;
                    }
                } else if nodes.is(system, &key, b":sync")? {
                    if nodes.is(system, &value, b"true")? {
                        out.sync = MARKER_YES;
                    } else if nodes.is(system, &value, b"false")? {
                        out.sync = MARKER_NO;
                    }
                }
            }
            at = crate::shape::shape::next_pair(system, nodes, at)?;
        }
        Ok(None)
    }

    fn begin(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: u32,
        shape: Shape,
    ) -> Result<Result<Ty, Fault>, Error> {
        let n = nodes.get(system, name)?;
        let mut t = [0u8; NAME_BYTES];
        let l = text(system, nodes, &n, &mut t)?;
        if Types::is_built_in(&t[..l]) {
            return Ok(Err(
                match bad(b"E006", name, &[b"`", &t[..l], b"` is a built-in type"]) {
                    Parsed::Bad(f) => f,
                    Parsed::Type(_) => return Err(Error::BadToken),
                },
            ));
        }
        let mut info = Info::new(shape, 0, 1);
        info.complete = false;
        let mut key = [0u8; crate::types::types::SCOPED];
        let kl = Types::scoped(self.scope, &t[..l], &mut key);
        let ty = self.intern(system, &key[..kl], &info)?;
        self.set_user(system, &t[..l], ty)?;
        Ok(Ok(ty))
    }

    pub fn declare_record(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: u32,
    ) -> Result<Option<Fault>, Error> {
        let n = nodes.get(system, name)?;
        let mut t = [0u8; NAME_BYTES];
        let l = text(system, nodes, &n, &mut t)?;
        if self.user(system, &t[..l])?.is_some() {
            return Ok(None);
        }
        Ok(self.begin(system, nodes, name, Shape::Record)?.err())
    }

    pub(crate) fn declared_regions(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        attrs: u32,
        out: &mut [u32; REGIONS],
    ) -> Result<Result<usize, Fault>, Error> {
        if attrs == NO_NODE || !crate::shape::shape::is_map(&nodes.get(system, attrs)?) {
            return Ok(Ok(0));
        }
        let mut k = nodes.get(system, attrs)?.first;
        while k != NO_NODE {
            let key = nodes.get(system, k)?;
            if key.next == NO_NODE {
                break;
            }
            if nodes.is(system, &key, b":regions")? {
                let list = nodes.get(system, key.next)?;
                if list.kind != Kind::List {
                    return Ok(Err(region_fault(
                        key.next,
                        &[b"regions are a vector of names, {:regions [a b]}"],
                    )));
                }
                let mut count = 0;
                let mut at = list.first;
                while at != NO_NODE {
                    let n = nodes.get(system, at)?;
                    if n.kind != Kind::Symbol {
                        return Ok(Err(region_fault(at, &[b"a region is a symbol"])));
                    }
                    if count == REGIONS {
                        return Ok(Err(region_fault(
                            at,
                            &[b"a record declares at most 8 regions"],
                        )));
                    }
                    let mut t = [0u8; NAME_BYTES];
                    let l = text(system, nodes, &n, &mut t)?;
                    let w = self.word(system, &t[..l])?;
                    let mut i = 0;
                    while i < count {
                        if out[i] == w {
                            return Ok(Err(region_fault(
                                at,
                                &[b"region `", &t[..l], b"` is declared twice"],
                            )));
                        }
                        i += 1;
                    }
                    out[count] = w;
                    count += 1;
                    at = n.next;
                }
                return Ok(Ok(count));
            }
            k = crate::shape::shape::next_pair(system, nodes, k)?;
        }
        Ok(Ok(0))
    }

    pub fn enumeration(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        form: u32,
    ) -> Result<Option<Fault>, Error> {
        let root = nodes.get(system, form)?;
        let name = nodes.get(system, root.first)?.next;
        let attrs = nodes.get(system, name)?.next;
        let repr_index = nodes.get(system, attrs)?.next;
        let ty = match self.begin(system, nodes, name, Shape::Enum)? {
            Ok(t) => t,
            Err(f) => return Ok(Some(f)),
        };
        let repr = match self.parse(system, nodes, repr_index)? {
            Parsed::Type(t) => t,
            Parsed::Bad(f) => return Ok(Some(f)),
        };
        let r = self.info(system, repr)?;
        if (!r.integral() && r.shape != Shape::Bool) || r.caps {
            return Ok(fault(bad(
                b"E006",
                repr_index,
                &[b"an enum is represented by an integer type such as u8 or i32"],
            )));
        }
        let mut count = 0u64;
        let first = self.case_count();
        let cases = nodes.get(system, repr_index)?.next;
        let listed = nodes.get(system, cases)?.first;
        let mut at = listed;
        while at != NO_NODE {
            let case_node = nodes.get(system, at)?;
            if let Some(f) = long_field(&case_node, at) {
                return Ok(Some(f));
            }
            if let Some(f) = repeated(system, nodes, listed, at, false, b"case")? {
                return Ok(Some(f));
            }
            let value = case_node.next;
            let v = nodes.get(system, value)?;
            if v.kind == Kind::Integer && r.fits(v.value, v.negative) {
                let mut t = [0u8; NAME_BYTES];
                let case_node = nodes.get(system, at)?;
                let n = text(system, nodes, &case_node, &mut t)?;
                let mut m = Field::new(self.word(system, &t[..n])?, ty);
                m.offset = if v.negative {
                    (v.value as u64).wrapping_neg()
                } else {
                    v.value as u64
                };
                self.add_case(system, &m)?;
            }
            if v.kind != Kind::Integer || !r.fits(v.value, v.negative) {
                let mut rt = [0u8; 512];
                let n = self.text(system, repr, &mut rt)?;
                return Ok(fault(bad(
                    b"E005",
                    value,
                    &[b"this case's value does not fit the enum's type ", &rt[..n]],
                )));
            }
            count += 1;
            at = crate::shape::shape::next_pair(system, nodes, at)?;
        }
        let mut info = r;
        info.shape = Shape::Enum;
        info.element = repr;
        info.count = count;
        info.complete = true;
        self.set_info(system, ty, &info)?;
        self.set_enum_cases(system, ty, first)?;
        Ok(None)
    }

    pub(crate) fn field_regions(
        &mut self,
        system: &mut System,
        ty: Ty,
        declared: &[u32],
        union: bool,
        field: &[u8],
        node: u32,
    ) -> Result<Option<Fault>, Error> {
        if !self.holds_lease(system, ty)? {
            return Ok(None);
        }
        if union {
            return Ok(Some(lease_fault(
                b"E005",
                node,
                &[
                    b"union member `",
                    field,
                    b"` holds a lease, which a union cannot track; use a variant",
                ],
            )));
        }
        let mut regions = [0u32; REGIONS];
        let (count, elided) = self.lease_regions(system, ty, &mut regions)?;
        let static_word = self.word(system, b"static")?;
        let mut all_static = !elided && count > 0;
        let mut s = 0;
        while s < count {
            if regions[s] != static_word {
                all_static = false;
            }
            s += 1;
        }
        if all_static {
            return Ok(None);
        }
        if declared.is_empty() {
            return Ok(Some(lease_fault(b"L006", node, &[b"field `", field, b"` holds a lease, so its type declares regions, as Rust's struct S<'a>: {:regions [a]}"])));
        }
        if elided && declared.len() > 1 {
            return Ok(Some(lease_fault(
                b"L006",
                node,
                &[
                    b"field `",
                    field,
                    b"`: with several regions declared, each lease names one, :region r",
                ],
            )));
        }
        let mut i = 0;
        while i < count {
            if regions[i] == static_word {
                i += 1;
                continue;
            }
            if regions[i] & FROM != 0 {
                return Ok(Some(lease_fault(
                    b"E004",
                    node,
                    &[
                        b"field `",
                        field,
                        b"`: a field's lease names a region, :region r, not :from",
                    ],
                )));
            }
            let mut found = false;
            let mut j = 0;
            while j < declared.len() {
                found = found || declared[j] == regions[i];
                j += 1;
            }
            if !found {
                return Ok(Some(lease_fault(
                    b"L006",
                    node,
                    &[
                        b"field `",
                        field,
                        b"` names a region its type does not declare in {:regions [...]}",
                    ],
                )));
            }
            i += 1;
        }
        Ok(None)
    }

    pub fn record(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        form: u32,
        union: bool,
    ) -> Result<Option<Fault>, Error> {
        let root = nodes.get(system, form)?;
        let name = nodes.get(system, root.first)?.next;
        let attrs = nodes.get(system, name)?.next;
        let shape = if union { Shape::Union } else { Shape::Record };
        let ty = match self.begin(system, nodes, name, shape)? {
            Ok(t) => t,
            Err(f) => return Ok(Some(f)),
        };
        let mut a = Attributes {
            packed: 0,
            align: 0,
            send: MARKER_AUTO,
            sync: MARKER_AUTO,
        };
        if let Some(f) = self.attributes(system, nodes, attrs, &mut a)? {
            return Ok(Some(f));
        }
        let mut d = [0u8; NAME_BYTES];
        if let Some(dl) =
            crate::shape::shape::attr_text(system, nodes, attrs, b":destructor", &mut d)?
        {
            self.set_destructor(system, ty, &d[..dl])?;
        }
        let mut declared = [0u32; REGIONS];
        let regions = match self.declared_regions(system, nodes, attrs, &mut declared)? {
            Ok(n) => n,
            Err(f) => return Ok(Some(f)),
        };
        let first = self.field_count();
        let mut bits = 0u64;
        let mut end = 0u64;
        let mut align = 1u64;
        let mut caps = false;
        let mut count = 0u32;
        let fields = nodes.get(system, attrs)?.next;
        let listed = nodes.get(system, fields)?.first;
        let mut at = listed;
        while at != NO_NODE {
            let raw_next = nodes.get(system, at)?.next;
            let (fname_at, meta_ghost) = crate::shape::shape::binding_ghost(system, nodes, at)?;
            let fname = nodes.get(system, fname_at)?;
            if let Some(f) = long_field(&fname, fname_at) {
                return Ok(Some(f));
            }
            if let Some(f) = repeated(system, nodes, listed, at, true, b"field")? {
                return Ok(Some(f));
            }
            let mut t = [0u8; NAME_BYTES];
            let l = text(system, nodes, &fname, &mut t)?;
            let field_ty = match self.parse(system, nodes, raw_next)? {
                Parsed::Type(t) => t,
                Parsed::Bad(fault) => return Ok(Some(fault)),
            };
            if self.holds_label(system, field_ty)? {
                return Ok(fault(label_escapes(raw_next)));
            }
            if union && self.holds_tracked(system, field_ty)? {
                return Ok(Some(lease_fault(
                    b"E005",
                    raw_next,
                    &[
                        b"union member `",
                        &t[..l],
                        b"` holds an owner, lease or capability, which a union cannot track or release; use a variant (a plain (ptr T) member is allowed)",
                    ],
                )));
            }
            if let Some(f) = self.field_regions(
                system,
                field_ty,
                &declared[..regions],
                union,
                &t[..l],
                raw_next,
            )? {
                return Ok(Some(f));
            }
            let e = self.info(system, field_ty)?;
            let mut width: Option<u64> = None;
            let mut whole = false;
            let mut is_ghost = meta_ghost;
            let mut field_align = e.align;
            let type_node = nodes.get(system, raw_next)?;
            let field_map = if type_node.next != NO_NODE
                && crate::shape::shape::is_map(&nodes.get(system, type_node.next)?)
            {
                type_node.next
            } else {
                NO_NODE
            };
            if field_map != NO_NODE {
                let fa = nodes.get(system, field_map)?;
                let mut k = fa.first;
                while k != NO_NODE {
                    let key = nodes.get(system, k)?;
                    if key.next == NO_NODE {
                        break;
                    }
                    if nodes.is(system, &key, b":no-subobject-bounds")? {
                        let v = nodes.get(system, key.next)?;
                        whole = nodes.is(system, &v, b"true")?;
                    } else if nodes.is(system, &key, b":ghost")? {
                        let v = nodes.get(system, key.next)?;
                        if nodes.is(system, &v, b"true")? {
                            is_ghost = true;
                        }
                    }
                    {
                        let value = nodes.get(system, key.next)?;
                        if nodes.is(system, &key, b":bits")? {
                            if !e.integral() && e.shape != Shape::Bool && e.shape != Shape::Enum {
                                return Ok(fault(bad(
                                    b"E006",
                                    k,
                                    &[
                                        b"field `",
                                        &t[..l],
                                        b"`: only an integer field may have :bits w",
                                    ],
                                )));
                            }
                            if e.caps {
                                return Ok(fault(bad(
                                    b"E006",
                                    k,
                                    &[
                                        b"field `",
                                        &t[..l],
                                        b"` holds a capability and may not be a bit-field",
                                    ],
                                )));
                            }
                            if value.kind != Kind::Integer
                                || value.negative
                                || value.value > (e.size * 8) as u128
                            {
                                return Ok(fault(bad(
                                    b"E006",
                                    key.next,
                                    &[
                                        b"field `",
                                        &t[..l],
                                        b"`: :bits w is at most the width of its type",
                                    ],
                                )));
                            }
                            width = Some(value.value as u64);
                        } else if nodes.is(system, &key, b":align")? {
                            if value.kind != Kind::Integer
                                || !power_of_two(value.value)
                                || value.value > 4096
                            {
                                return Ok(fault(bad(
                                    b"E006",
                                    key.next,
                                    &[b"an alignment is a power of two from 1 to 4096"],
                                )));
                            }
                            if value.value as u64 > field_align {
                                field_align = value.value as u64;
                            }
                        }
                    }
                    k = crate::shape::shape::next_pair(system, nodes, k)?;
                }
            }
            if is_ghost {
                let mut field = Field::new(self.word(system, &t[..l])?, field_ty);
                field.ghost = true;
                field.offset = 0;
                self.add_field(system, &field)?;
                count += 1;
                at = crate::shape::shape::next_field(system, nodes, at)?;
                continue;
            }
            if !e.sized || !e.complete {
                let what: &[u8] = if field_ty == ty {
                    b"` holds the record itself; point to it with (ptr T) or (own T)"
                } else {
                    b"` has a type of unknown size"
                };
                return Ok(fault(bad(
                    b"E006",
                    raw_next,
                    &[b"field `", &t[..l], what],
                )));
            }
            if a.packed > 0 && field_align > a.packed {
                field_align = a.packed;
            }
            let mut field = Field::new(self.word(system, &t[..l])?, field_ty);
            field.whole = whole;
            match width {
                Some(w) => {
                    field.bitfield = true;
                    field.width = w as u32;
                    let unit = e.align * 8;
                    if union {
                        field.offset = 0;
                    } else if w == 0 {
                        bits = align_up(bits, unit);
                        field.offset = bits;
                    } else {
                        if a.packed == 0 && bits / unit != (bits + w - 1) / unit {
                            bits = align_up(bits, unit);
                        }
                        field.offset = bits;
                        bits += w;
                    }
                    if w > 0 && field_align > align {
                        align = field_align;
                    }
                    let used = field.offset + w;
                    if used.div_ceil(8) > end {
                        end = used.div_ceil(8);
                    }
                }
                None => {
                    let offset = if union {
                        0
                    } else {
                        align_up(bits.div_ceil(8), field_align)
                    };
                    if e.caps && offset % self.cap != 0 {
                        let mut o = super::key::Key::new();
                        o.number(offset as u128, false);
                        let mut c = super::key::Key::new();
                        c.number(self.cap as u128, false);
                        return Ok(fault(bad(
                            b"E006",
                            at,
                            &[
                                b"field `",
                                &t[..l],
                                b"` holds a capability but is at offset ",
                                o.get(),
                                b"; a capability needs an offset that is a multiple of ",
                                c.get(),
                            ],
                        )));
                    }
                    field.offset = offset * 8;
                    if !union {
                        bits = (offset + e.size) * 8;
                    }
                    if offset + e.size > end {
                        end = offset + e.size;
                    }
                    if field_align > align {
                        align = field_align;
                    }
                }
            }
            caps = caps || e.caps;
            self.add_field(system, &field)?;
            count += 1;
            at = crate::shape::shape::next_field(system, nodes, at)?;
        }
        if a.align > align {
            align = a.align;
        }
        if caps && align < self.cap {
            return Ok(fault(bad(b"E006", attrs, &[b"this type holds a capability, so it must be capability-aligned; :packed n lowers its alignment"])));
        }
        let mut info = Info::new(shape, align_up(end, align), align);
        info.caps = caps;
        info.first = first;
        info.fields = count;
        info.regions = regions as u8;
        info.send = a.send;
        info.sync = a.sync;
        self.set_info(system, ty, &info)?;
        Ok(None)
    }

    pub fn variant(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        form: u32,
    ) -> Result<Option<Fault>, Error> {
        let root = nodes.get(system, form)?;
        let name = nodes.get(system, root.first)?.next;
        let attrs = nodes.get(system, name)?.next;
        let ty = match self.begin(system, nodes, name, Shape::Variant)? {
            Ok(t) => t,
            Err(f) => return Ok(Some(f)),
        };
        let mut a = Attributes {
            packed: 0,
            align: 0,
            send: MARKER_AUTO,
            sync: MARKER_AUTO,
        };
        if let Some(f) = self.attributes(system, nodes, attrs, &mut a)? {
            return Ok(Some(f));
        }
        let mut declared = [0u32; REGIONS];
        let regions = match self.declared_regions(system, nodes, attrs, &mut declared)? {
            Ok(n) => n,
            Err(f) => return Ok(Some(f)),
        };
        let mut cases = 0u64;
        let mut largest = 0u64;
        let mut align = 1u64;
        let mut caps = false;
        let alternatives = nodes.get(system, attrs)?.next;
        let listed = nodes.get(system, alternatives)?.first;
        let mut at = listed;
        while at != NO_NODE {
            let case_node = nodes.get(system, at)?;
            if let Some(f) = long_field(&case_node, at) {
                return Ok(Some(f));
            }
            if let Some(f) = repeated(system, nodes, listed, at, false, b"case")? {
                return Ok(Some(f));
            }
            let fields = case_node.next;
            let mut offset = 0u64;
            let named = nodes.get(system, fields)?.first;
            let mut k = named;
            while k != NO_NODE {
                if let Some(f) = long_field(&nodes.get(system, k)?, k) {
                    return Ok(Some(f));
                }
                if let Some(f) = repeated(system, nodes, named, k, false, b"field")? {
                    return Ok(Some(f));
                }
                let field_type = nodes.get(system, k)?.next;
                let field_ty = match self.parse(system, nodes, field_type)? {
                    Parsed::Type(t) => t,
                    Parsed::Bad(fault) => return Ok(Some(fault)),
                };
                if self.holds_label(system, field_ty)? {
                    return Ok(fault(label_escapes(field_type)));
                }
                {
                    let mut ft = [0u8; NAME_BYTES];
                    let kn = nodes.get(system, k)?;
                    let fl = text(system, nodes, &kn, &mut ft)?;
                    if let Some(f) = self.field_regions(
                        system,
                        field_ty,
                        &declared[..regions],
                        false,
                        &ft[..fl],
                        field_type,
                    )? {
                        return Ok(Some(f));
                    }
                }
                let e = self.info(system, field_ty)?;
                if !e.sized || !e.complete {
                    return Ok(fault(bad(
                        b"E006",
                        k,
                        &[b"a case field needs a type of known size"],
                    )));
                }
                offset = align_up(offset, e.align) + e.size;
                if e.align > align {
                    align = e.align;
                }
                caps = caps || e.caps;
                k = crate::shape::shape::next_pair(system, nodes, k)?;
            }
            if offset > largest {
                largest = offset;
            }
            cases += 1;
            at = crate::shape::shape::next_pair(system, nodes, at)?;
        }
        let tag = tag_bytes(cases);
        if tag > align {
            align = tag;
        }
        if a.align > align {
            align = a.align;
        }
        let base = align_up(tag, align);
        let entries = self.case_count();
        let mut number = 0u64;
        let mut at = nodes.get(system, alternatives)?.first;
        while at != NO_NODE {
            let mut t = [0u8; NAME_BYTES];
            let case_node = nodes.get(system, at)?;
            let n = text(system, nodes, &case_node, &mut t)?;
            let fields = case_node.next;
            let mut width = 0u32;
            let mut k = nodes.get(system, fields)?.first;
            while k != NO_NODE {
                width += 1;
                k = crate::shape::shape::next_pair(system, nodes, k)?;
            }
            let mut m = Field::new(self.word(system, &t[..n])?, UNIT);
            m.offset = number;
            m.width = width;
            self.add_case(system, &m)?;
            let mut offset = 0u64;
            let mut k = nodes.get(system, fields)?.first;
            while k != NO_NODE {
                let name_node = nodes.get(system, k)?;
                let field_ty = match self.parse(system, nodes, name_node.next)? {
                    Parsed::Type(t) => t,
                    Parsed::Bad(fault) => return Ok(Some(fault)),
                };
                let e = self.info(system, field_ty)?;
                offset = align_up(offset, e.align);
                let mut ft = [0u8; NAME_BYTES];
                let fl = text(system, nodes, &name_node, &mut ft)?;
                let mut f = Field::new(self.word(system, &ft[..fl])?, field_ty);
                f.offset = (base + offset) * 8;
                self.add_case(system, &f)?;
                offset += e.size;
                k = crate::shape::shape::next_pair(system, nodes, k)?;
            }
            number += 1;
            at = crate::shape::shape::next_pair(system, nodes, at)?;
        }
        let mut info = Info::new(Shape::Variant, align_up(base + largest, align), align);
        info.caps = caps;
        info.count = cases;
        info.first = entries;
        info.fields = (self.case_count() - entries) as u32;
        info.regions = regions as u8;
        info.send = a.send;
        info.sync = a.sync;
        self.set_info(system, ty, &info)?;
        Ok(None)
    }
}

fn fault(parsed: Parsed) -> Option<Fault> {
    match parsed {
        Parsed::Bad(f) => Some(f),
        Parsed::Type(_) => None,
    }
}

fn lease_fault(code: &'static [u8], node: u32, parts: &[&[u8]]) -> Fault {
    match bad(code, node, parts) {
        Parsed::Bad(f) => f,
        Parsed::Type(_) => Fault {
            code,
            node,
            message: crate::shape::message::Message::new(),
        },
    }
}

fn long_field(node: &cap_common::lisp::node::Node, at: u32) -> Option<Fault> {
    if node.text_length > crate::shape::shape::NAME {
        fault(bad(
            b"R010",
            at,
            &[b"a field or case name longer than 260 bytes"],
        ))
    } else {
        None
    }
}

fn power_of_two(v: u128) -> bool {
    v != 0 && v & (v - 1) == 0
}

fn region_fault(node: u32, parts: &[&[u8]]) -> Fault {
    lease_fault(b"E004", node, parts)
}

fn repeated(
    system: &mut System,
    nodes: &mut Nodes,
    first: u32,
    at: u32,
    field: bool,
    what: &[u8],
) -> Result<Option<Fault>, Error> {
    let (at_inner, _) = if field {
        crate::shape::shape::binding_ghost(system, nodes, at)?
    } else {
        (at, false)
    };
    let n = nodes.get(system, at_inner)?;
    let mut t = [0u8; NAME_BYTES];
    let l = text(system, nodes, &n, &mut t)?;
    let mut e = [0u8; NAME_BYTES];
    let mut k = first;
    while k != at && k != NO_NODE {
        let (k_inner, _) = if field {
            crate::shape::shape::binding_ghost(system, nodes, k)?
        } else {
            (k, false)
        };
        let earlier = nodes.get(system, k_inner)?;
        if earlier.text_length == n.text_length
            && text(system, nodes, &earlier, &mut e)? == l
            && e[..l] == t[..l]
        {
            return Ok(fault(bad(
                b"E002",
                at,
                &[what, b" `", &t[..l], b"` is named twice"],
            )));
        }
        k = if field {
            crate::shape::shape::next_field(system, nodes, k)?
        } else {
            crate::shape::shape::next_pair(system, nodes, k)?
        };
    }
    Ok(None)
}
