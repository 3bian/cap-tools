// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind as Atom;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_infer::text::{Name, Text};

use crate::typing::declarations::{Entry, Field, Meaning};
use crate::typing::fault::Fault;
use crate::typing::source::{
    bytes, child, first, get, head, is_map, is_vector, literal, lookup, next, symbol,
};
use crate::typing::state::NO_BODY;
use crate::typing::types::{
    F32, F64, F128, I8, I16, I32, I64, I128, INTCAP, ISIZE, Kind, NO_LENGTH, U8, U16, U32, U64,
    U128, UINTCAP, USIZE,
};

use super::Typing;
use super::emit::{cap_name, is_restrict};

impl Typing {
    pub fn alignment(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        v: u32,
    ) -> Result<u64, Fault> {
        if get(system, nodes, v)?.kind == Atom::Boolean {
            return Ok(16);
        }
        if let Some(h) = symbol(system, nodes, v)?
            && h.is(b"true")
        {
            return Ok(16);
        }
        match self.constant_value(system, nodes, v)? {
            Some(a) if a > 0 && (a & (a - 1)) == 0 => Ok(a as u64),
            _ => {
                Err(self
                    .uncovered(&[b"an `aligned` attribute that is not a constant power of two"]))
            }
        }
    }

    pub fn deftype(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
    ) -> Result<(), Fault> {
        let name = self.name_at(system, nodes, at, 1)?;
        let mut t = child(system, nodes, at, 2)?;
        let mut callback = false;
        let mut mode: Option<Name> = None;
        if is_map(system, nodes, t)? {
            let m = lookup(system, nodes, t, b":mode")?;
            if m != NO_NODE {
                mode = symbol(system, nodes, m)?;
            }
            if self.callback_attribute(system, nodes, t)? {
                callback = true;
            } else if !self.quiet_typedef_attributes(system, nodes, t)? {
                return Err(self.uncovered(&[b"an attribute on the typedef `", name.get(), b"`"]));
            }
            t = next(system, nodes, t)?;
        }
        let ty = if name.is(b"size_t") {
            USIZE
        } else if name.is(b"ptrdiff_t") || name.is(b"ssize_t") {
            ISIZE
        } else {
            self.ctype(system, nodes, t)?
        };
        let ty = match mode {
            Some(m) => {
                let signed = self.types.get(self.types.plain(ty)).signed;
                match m.get() {
                    b"QI" | b"__QI__" | b"byte" | b"__byte__" => {
                        if signed {
                            I8
                        } else {
                            U8
                        }
                    }
                    b"HI" | b"__HI__" => {
                        if signed {
                            I16
                        } else {
                            U16
                        }
                    }
                    b"SI" | b"__SI__" => {
                        if signed {
                            I32
                        } else {
                            U32
                        }
                    }
                    b"DI" | b"__DI__" => {
                        if signed {
                            I64
                        } else {
                            U64
                        }
                    }
                    b"TI" | b"__TI__" => {
                        if signed {
                            I128
                        } else {
                            U128
                        }
                    }
                    b"SF" | b"__SF__" => F32,
                    b"DF" | b"__DF__" => F64,
                    b"TF" | b"__TF__" => F128,
                    b"word" | b"__word__" | b"unwind_word" | b"__unwind_word__" => {
                        if self.types.target.long >= 8 {
                            if signed { I64 } else { U64 }
                        } else if signed {
                            I32
                        } else {
                            U32
                        }
                    }
                    b"pointer" | b"__pointer__" => {
                        if self.types.target.pointer > self.types.target.long {
                            if signed { INTCAP } else { UINTCAP }
                        } else if signed {
                            ISIZE
                        } else {
                            USIZE
                        }
                    }
                    _ => ty,
                }
            }
            None => ty,
        };
        let ty = if callback {
            self.types.callback(ty)?
        } else {
            ty
        };
        if !self.cpp {
            self.types.name_unnamed(ty, name.get());
        }
        let value = self.cpp_const_levels(system, nodes, t)? as i64;
        let mut ty = ty;
        if value == 0
            && at == 0
            && let Some(a) = self.types.alias(name.get(), ty)?
        {
            if self.quiet {
                if self.in_header() {
                    self.mark_type_header(a);
                } else {
                    self.mark_type_main(a);
                }
            } else if !self.should_prune_type(a) {
                self.w(system, b"(deftype ")?;
                self.w(system, name.get())?;
                self.w(system, b" ")?;
                self.spell(system, ty)?;
                self.w(system, b")\n")?;
            }
            ty = a;
        } else if value == 0 && at == 0 {
            let tag = self.types.get(ty).name;
            let w = tag.get();
            let own = if w.starts_with(b"struct.") {
                &w[7..]
            } else if w.starts_with(b"union.") {
                &w[6..]
            } else {
                w
            };
            let mut spelled = Text::new();
            self.types.spell(ty, &mut spelled);
            if own != name.get()
                && spelled.get() != name.get()
                && self.name_record(system, name.get(), ty)?
                && !self.types.get(ty).complete
            {
                if self.quiet {
                    if self.in_header() {
                        self.mark_type_header(ty);
                    } else {
                        self.mark_type_main(ty);
                    }
                } else if !self.should_prune_type(ty) {
                    self.w(system, b"(deftype ")?;
                    self.w(system, name.get())?;
                    self.w(system, b" ")?;
                    self.spell(system, ty)?;
                    self.w(system, b")\n")?;
                    self.mark_record_name_written(system, name.get())?;
                }
            }
        }
        self.decls.add(
            system,
            &Entry {
                name,
                cap: name,
                meaning: Meaning::Typedef,
                ty,
                value,
            },
        )
    }

    pub fn enumeration(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
    ) -> Result<(), Fault> {
        let name = self.name_at(system, nodes, at, 1)?;
        let mut part = child(system, nodes, at, 2)?;
        let mut map = NO_NODE;
        let mut underlying = None;
        let mut scoped = false;
        let mut packed = false;
        if is_map(system, nodes, part)? {
            map = part;
            let u = lookup(system, nodes, part, b":cpp/underlying")?;
            if u != NO_NODE {
                underlying = Some(self.ctype(system, nodes, u)?);
            }
            scoped = lookup(system, nodes, part, b":cpp/scoped")? != NO_NODE;
            packed = lookup(system, nodes, part, b":packed")? != NO_NODE;
            part = next(system, nodes, part)?;
        }
        let fixed = match underlying {
            Some(t) => Some(t),
            None if scoped => Some(I32),
            None => None,
        };
        if part == NO_NODE {
            let mut ty = fixed.unwrap_or(U32);
            if self.cpp {
                let r = if self.types.get(self.types.plain(ty)).kind == Kind::Bool {
                    U8
                } else {
                    ty
                };
                ty = self.enum_type(&name, r)?;
            }
            return self.decls.add(
                system,
                &Entry {
                    name,
                    cap: name,
                    meaning: Meaning::Typedef,
                    ty,
                    value: 0,
                },
            );
        }
        let (low, high) = match fixed {
            Some(t) => self.range(t),
            None => (i64::MIN as i128, u64::MAX as i128),
        };
        let named_cpp_enum = self.cpp && !name.get().starts_with(b"enum.anonymous-");
        let mut enum_consts = [NO_BODY; 256];
        let mut enum_const_count = 0usize;
        let mut enum_const_overflow = false;
        let mut value: i128 = 0;
        let mut negative = false;
        let mut min_val: i128 = 0;
        let mut max_val: i128 = 0;
        let mut any_val = false;
        let mut c = first(system, nodes, part)?;
        while c != NO_NODE {
            let cn = get(system, nodes, c)?;
            let is_bool_enum = cn.kind == Atom::Boolean;
            let cname = if is_bool_enum {
                Name::from(if cn.value != 0 { b"true" } else { b"false" }).unwrap_or(Name::new())
            } else {
                match symbol(system, nodes, c)? {
                    Some(s) => s,
                    None => return Err(self.uncovered(&[b"an enumerator without a name"])),
                }
            };
            let v = next(system, nodes, c)?;
            if let Some(s) = symbol(system, nodes, v)?
                && s.is(b"_")
            {
            } else {
                value = match self.constant_value(system, nodes, v)? {
                    Some(x) => x,
                    None => {
                        return Err(self.uncovered(&[b"an enumerator whose value is not constant"]));
                    }
                };
            }
            if value < low || value > high {
                return Err(self.uncovered(&[b"an enumerator wider than its enum's type"]));
            }
            if !any_val {
                min_val = value;
                max_val = value;
                any_val = true;
            } else {
                if value < min_val {
                    min_val = value;
                }
                if value > max_val {
                    max_val = value;
                }
            }
            if value < 0 {
                negative = true;
            }
            if !is_bool_enum {
                let (cty, cspell): (u32, &[u8]) =
                    if value >= i32::MIN as i128 && value <= i32::MAX as i128 {
                        (I32, b" i32 ")
                    } else if value >= 0 && value <= u32::MAX as i128 {
                        (U32, b" u32 ")
                    } else if value < 0 {
                        (I64, b" i64 ")
                    } else {
                        (U64, b" u64 ")
                    };
                let cap_cname = cap_name(&cname);
                self.decls.add(
                    system,
                    &Entry {
                        name: cname,
                        cap: cap_cname,
                        meaning: Meaning::Constant,
                        ty: cty,
                        value: value as i64,
                    },
                )?;
                if self.quiet && at == 0 {
                    let ci = if self.in_header() {
                        self.mark_reach_prunable(cname.get())
                    } else {
                        self.mark_reach_root(cname.get())
                    };
                    if named_cpp_enum {
                        if enum_const_count < enum_consts.len() {
                            enum_consts[enum_const_count] = ci;
                            enum_const_count += 1;
                        } else {
                            enum_const_overflow = true;
                        }
                    }
                }
                if !named_cpp_enum
                    && !(at == 0
                        && self.flags.prune_headers
                        && self.in_header()
                        && self.unreached(cname.get()))
                {
                    self.w(system, b"(def ^:const ")?;
                    self.w(system, cap_cname.get())?;
                    self.w(system, cspell)?;
                    if cty == I32 {
                        self.number(system, value as i32 as i128)?;
                    } else {
                        self.number(system, value)?;
                    }
                    self.w(system, b")\n")?;
                }
            }
            value += 1;
            c = next(system, nodes, v)?;
        }
        let repr = match fixed {
            Some(t) => t,
            None if packed => {
                if negative {
                    if min_val >= i8::MIN as i128 && max_val <= i8::MAX as i128 {
                        I8
                    } else if min_val >= i16::MIN as i128 && max_val <= i16::MAX as i128 {
                        I16
                    } else if min_val >= i32::MIN as i128 && max_val <= i32::MAX as i128 {
                        I32
                    } else {
                        I64
                    }
                } else if max_val <= u8::MAX as i128 {
                    U8
                } else if max_val <= u16::MAX as i128 {
                    U16
                } else if max_val <= u32::MAX as i128 {
                    U32
                } else {
                    U64
                }
            }
            None if negative => {
                if min_val >= i32::MIN as i128 && max_val <= i32::MAX as i128 {
                    I32
                } else {
                    I64
                }
            }
            None => {
                if max_val <= u32::MAX as i128 {
                    U32
                } else {
                    U64
                }
            }
        };
        let repr = if named_cpp_enum && self.types.get(self.types.plain(repr)).kind == Kind::Bool {
            U8
        } else {
            repr
        };
        let ty = if named_cpp_enum {
            let ty = self.enum_type(&name, repr)?;
            if self.quiet && at == 0 {
                if self.in_header() && !enum_const_overflow {
                    self.mark_type_header(ty);
                    let mut ei = 0;
                    while ei < enum_const_count {
                        self.reach_use_type_from(enum_consts[ei], ty);
                        ei += 1;
                    }
                } else {
                    self.mark_type_main(ty);
                }
            }
            if !self.quiet && !(at == 0 && self.should_prune_type(ty)) {
                self.enum_form(system, nodes, &name, map, ty, part)?;
            }
            ty
        } else {
            repr
        };
        self.decls.add(
            system,
            &Entry {
                name,
                cap: name,
                meaning: Meaning::Typedef,
                ty,
                value: 0,
            },
        )
    }

    pub fn loc(&mut self, system: &mut System, nodes: &mut Nodes, index: u32) -> Result<(), Fault> {
        let f = child(system, nodes, index, 1)?;
        let mut name = [0u8; 1024];
        if f != NO_NODE
            && let Ok(Some(k)) = bytes(system, nodes, f, &mut name)
        {
            self.file[..k].copy_from_slice(&name[..k]);
            self.file_length = k;
        }
        let l = child(system, nodes, index, 2)?;
        if let Some(l) = literal(system, nodes, l)? {
            self.line = l as u32;
        }
        let c = child(system, nodes, index, 3)?;
        if let Some(c) = literal(system, nodes, c)? {
            self.column = c as u32;
        }
        Ok(())
    }

    pub fn name_at(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        n: u32,
    ) -> Result<Name, Fault> {
        let c = child(system, nodes, index, n)?;
        match symbol(system, nodes, c)? {
            Some(s) => Ok(s),
            None => Err(self.uncovered(&[b"a form without a name"])),
        }
    }

    pub fn record(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
        union: bool,
    ) -> Result<(), Fault> {
        let name = self.name_at(system, nodes, at, 1)?;
        let kind = if union { Kind::Union } else { Kind::Record };
        let t = self.types.tagged(kind, &name)?;
        if self.quiet && at == 0 {
            if self.in_header() {
                self.mark_type_header(t);
            } else {
                self.mark_type_main(t);
            }
        }
        let mut part = child(system, nodes, at, 2)?;
        let mut packed = false;
        let mut pack_align = 0u64;
        let mut aligned = 0u64;
        if is_map(system, nodes, part)? {
            self.record_attributes(
                system,
                nodes,
                part,
                &mut packed,
                &mut pack_align,
                &mut aligned,
            )?;
            part = next(system, nodes, part)?;
        }
        if part == NO_NODE {
            return Ok(());
        }
        if !is_vector(system, nodes, part)? {
            return Err(self.uncovered(&[b"a record without a field vector: `", name.get(), b"`"]));
        }
        let fresh = !self.decls.has_fields(system, t)?;
        if fresh && (!self.quiet || self.ahead != 0) && (!self.cpp || union) {
            self.settle_tag(system, t)?;
        }
        let mut size = 0u64;
        let mut bits = 0u64;
        let mut align = 1u64;
        let mut c = first(system, nodes, part)?;
        let mut has_lease = false;
        let mut k = 0;
        let saved_record = self.current_record;
        self.current_record = name;
        while c != NO_NODE {
            let mut fname = match symbol(system, nodes, c)? {
                Some(s) => s,
                None => {
                    self.current_record = saved_record;
                    return Err(self.uncovered(&[b"a field without a name"]));
                }
            };
            let tn = next(system, nodes, c)?;
            let mut ft = match self.ctype(system, nodes, tn) {
                Ok(v) => v,
                Err(e) => {
                    self.current_record = saved_record;
                    return Err(e);
                }
            };
            let mut after = next(system, nodes, tn)?;
            let mut bits_width: Option<u64> = None;
            let mut anonymous_field = false;
            let mut field_aligned = 0u64;
            if is_map(system, nodes, after)? {
                let bn = lookup(system, nodes, after, b":bits")?;
                if bn != NO_NODE
                    && let Some(bv) = self.constant_value(system, nodes, bn)?
                    && bv >= 0
                {
                    bits_width = Some(bv as u64);
                }
                if lookup(system, nodes, after, b":anonymous")? != NO_NODE {
                    anonymous_field = true;
                }
                field_aligned = self.field_alignment(system, nodes, after)?;
                after = next(system, nodes, after)?;
            }
            if (anonymous_field || bits_width.is_some()) && fname.get() == b"_" {
                let mut abuf = [0u8; 32];
                let prefix: &[u8] = if anonymous_field {
                    b"__anon_"
                } else {
                    b"__pad_"
                };
                abuf[..prefix.len()].copy_from_slice(prefix);
                let mut d = [0u8; 20];
                let dn = cap_common::text::number::decimal(k as u64, &mut d);
                abuf[prefix.len()..prefix.len() + dn].copy_from_slice(&d[..dn]);
                if let Some(an) = Name::from(&abuf[..prefix.len() + dn]) {
                    fname = an;
                }
            }
            let mut f = self.types.get(ft);
            let is_fam = f.kind == Kind::Fam || (f.kind == Kind::Array && f.length == NO_LENGTH);
            if !f.complete && !is_fam {
                self.current_record = saved_record;
                return Err(self.uncovered(&[b"field `", fname.get(), b"` of incomplete type"]));
            }
            if is_fam {
                if union || k == 0 || after != NO_NODE {
                    self.current_record = saved_record;
                    return Err(self.uncovered(&[b"flexible array member `", fname.get(), b"`"]));
                }
                if f.kind != Kind::Fam {
                    ft = self.types.fam(f.inner)?;
                    f = self.types.get(ft);
                }
            }
            let mut fa = if packed {
                1
            } else if pack_align > 0 && pack_align < f.align {
                pack_align
            } else {
                f.align
            };
            if field_aligned > fa {
                fa = field_aligned;
            }
            let mut offset = 0;
            if union {
                if f.size > size {
                    size = f.size;
                }
            } else if let Some(w) = bits_width {
                let unit = fa * 8;
                if w == 0 {
                    if unit > 0 {
                        bits = bits.div_ceil(unit) * unit;
                    }
                    offset = bits / 8;
                } else {
                    if !packed
                        && pack_align == 0
                        && unit > 0
                        && bits / unit != (bits + w - 1) / unit
                    {
                        bits = bits.div_ceil(unit) * unit;
                    }
                    offset = bits / 8;
                    bits += w;
                    let used = bits.div_ceil(8);
                    if used > size {
                        size = used;
                    }
                }
            } else {
                offset = bits.div_ceil(8).div_ceil(fa) * fa;
                bits = (offset + f.size) * 8;
                if offset + f.size > size {
                    size = offset + f.size;
                }
            }
            if fa > align {
                align = fa;
            }
            if !union && self.types.holds_lease(ft) {
                has_lease = true;
            }
            if fresh {
                self.decls.add_field(
                    system,
                    &Field {
                        record: t,
                        name: fname,
                        ty: ft,
                        offset: offset as u32,
                    },
                )?;
                let mask = self.cpp_const_levels(system, nodes, tn)?;
                if mask != 0 {
                    self.cpp_note_field_consts(t, &fname, mask)?;
                }
            }
            k += 1;
            c = after;
        }
        if aligned > align {
            align = aligned;
        }
        size = size.div_ceil(align) * align;
        self.types.complete(t, size, align);
        if has_lease {
            self.types.set_has_lease(t, true);
        }
        let writing = !(self.quiet
            || (self.ahead == 1 && self.deferred == 0)
            || (self.ahead == 2 && self.deferred > 0)
            || (at == 0 && self.should_prune_type(t)));
        if writing {
            self.w(system, if union { b"(union " } else { b"(record " })?;
            let mut written = Text::new();
            self.types.record_name(t, &mut written);
            self.w(system, written.get())?;
            self.w(system, b" {:repr :c")?;
            if self.types.get(t).typedef {
                self.w(system, b", :c/typedef true")?;
            }
            if has_lease {
                self.w(system, b", :regions [a]")?;
            }
            self.cpp_record_attributes(system, nodes, at)?;
            if packed {
                self.w(system, b", :packed true")?;
            } else if pack_align > 0 {
                self.w(system, b", :packed ")?;
                self.number(system, pack_align as i128)?;
            }
            if aligned > 0 {
                self.w(system, b", :align ")?;
                self.number(system, aligned as i128)?;
            }
            self.w(system, b"} [")?;
            let mut c2 = first(system, nodes, part)?;
            let mut k2 = 0usize;
            while c2 != NO_NODE {
                let mut fname = match symbol(system, nodes, c2)? {
                    Some(s) => s,
                    None => {
                        self.current_record = saved_record;
                        return Err(self.uncovered(&[b"a field without a name"]));
                    }
                };
                let tn = next(system, nodes, c2)?;
                let mut ft = match self.ctype(system, nodes, tn) {
                    Ok(v) => v,
                    Err(e) => {
                        self.current_record = saved_record;
                        return Err(e);
                    }
                };
                let mut after = next(system, nodes, tn)?;
                let mut capture = Name::new();
                let mut default_val = NO_NODE;
                let mut bits_width: Option<u64> = None;
                let mut anonymous_field = false;
                let mut field_aligned = 0u64;
                let mut field_map = NO_NODE;
                if is_map(system, nodes, after)? {
                    field_map = after;
                    if self.cpp {
                        let v = lookup(system, nodes, after, b":cpp/capture")?;
                        if v != NO_NODE
                            && let Some(s) = symbol(system, nodes, v)?
                        {
                            capture = s;
                        }
                        let dv = lookup(system, nodes, after, b":cpp/default")?;
                        if dv != NO_NODE {
                            default_val = dv;
                        }
                    }
                    let bn = lookup(system, nodes, after, b":bits")?;
                    if bn != NO_NODE
                        && let Some(bv) = self.constant_value(system, nodes, bn)?
                        && bv >= 0
                    {
                        bits_width = Some(bv as u64);
                    }
                    if lookup(system, nodes, after, b":anonymous")? != NO_NODE {
                        anonymous_field = true;
                    }
                    field_aligned = self.field_alignment(system, nodes, after)?;
                    after = next(system, nodes, after)?;
                }
                if (anonymous_field || bits_width.is_some()) && fname.get() == b"_" {
                    let mut abuf = [0u8; 32];
                    let prefix: &[u8] = if anonymous_field {
                        b"__anon_"
                    } else {
                        b"__pad_"
                    };
                    abuf[..prefix.len()].copy_from_slice(prefix);
                    let mut d = [0u8; 20];
                    let dn = cap_common::text::number::decimal(k2 as u64, &mut d);
                    abuf[prefix.len()..prefix.len() + dn].copy_from_slice(&d[..dn]);
                    if let Some(an) = Name::from(&abuf[..prefix.len() + dn]) {
                        fname = an;
                    }
                }
                let f = self.types.get(ft);
                let is_fam =
                    f.kind == Kind::Fam || (f.kind == Kind::Array && f.length == NO_LENGTH);
                if is_fam && f.kind != Kind::Fam {
                    ft = self.types.fam(f.inner)?;
                }
                let mut field_text = Text::new();
                if k2 > 0 {
                    field_text.put(b", ");
                }
                field_text.put(fname.get());
                field_text.put(b" ");
                self.types.spell(ft, &mut field_text);
                let mask = self.cpp_const_levels(system, nodes, tn)?;
                let mut keys = Text::new();
                if is_restrict(system, nodes, tn)? {
                    keys.put(b", :restrict true");
                }
                if !capture.get().is_empty() {
                    keys.put(b", :cpp/capture ");
                    keys.put(capture.get());
                }
                if default_val != NO_NODE
                    && let Some(cv) = self.constant_value(system, nodes, default_val)?
                {
                    keys.put(b", :cpp/default ");
                    let mut dbuf = [0u8; 32];
                    let dn = if cv < 0 {
                        keys.put(b"-");
                        cap_common::text::number::decimal(cv.unsigned_abs() as u64, &mut dbuf)
                    } else {
                        cap_common::text::number::decimal(cv as u64, &mut dbuf)
                    };
                    keys.put(&dbuf[..dn]);
                }
                if let Some(bw) = bits_width {
                    keys.put(b", :bits ");
                    let mut d = [0u8; 20];
                    let dn = cap_common::text::number::decimal(bw, &mut d);
                    keys.put(&d[..dn]);
                }
                if field_aligned > 0 {
                    keys.put(b", :align ");
                    let mut d = [0u8; 20];
                    let dn = cap_common::text::number::decimal(field_aligned, &mut d);
                    keys.put(&d[..dn]);
                }
                if field_map != NO_NODE {
                    self.field_safety_attributes(system, nodes, field_map, &mut keys)?;
                }
                if let Some(h) = head(system, nodes, tn)?
                    && h.is(b"attributes")
                {
                    let amap = child(system, nodes, tn, 1)?;
                    if amap != NO_NODE && is_map(system, nodes, amap)? {
                        self.field_safety_attributes(system, nodes, amap, &mut keys)?;
                    }
                }
                if mask != 0 {
                    keys.put(b", ");
                    crate::typing::cpp::put_const_levels(&mut keys, b":cpp/const", mask);
                }
                self.cpp_fn_consts(system, nodes, tn, true, &mut keys)?;
                if keys.length > 0 {
                    field_text.put(b" {");
                    field_text.put(&keys.get()[2..]);
                    field_text.put(b"}");
                }
                if field_text.full {
                    self.current_record = saved_record;
                    return Err(Fault::new(b"R010", b"a record field too long to write"));
                }
                self.w(system, field_text.get())?;
                k2 += 1;
                c2 = after;
            }
            self.w(system, b"])\n")?;
            self.types.mark_emitted(t);
        }
        self.current_record = saved_record;
        if writing && self.cpp {
            let rmap = child(system, nodes, at, 2)?;
            if rmap != NO_NODE && is_map(system, nodes, rmap)? {
                let dv = lookup(system, nodes, rmap, b":destructor")?;
                if dv != NO_NODE
                    && let Some(dtor) = symbol(system, nodes, dv)?
                    && let Some(e) = self.decls.find(system, &dtor)?
                    && self.types.get(e.ty).kind == Kind::Function
                {
                    self.mention(system, &dtor, e.ty)?;
                }
            }
        }
        if writing {
            let mut names = Text::new();
            self.types.record_typedefs(t, &mut names, !self.quiet);
            self.w(system, names.get())?;
            self.flush_deferred_externs(system)?;
        }
        Ok(())
    }

    pub fn settle_tags(&mut self, system: &mut System) -> Result<(), Fault> {
        let mut t = 0;
        while t < self.types.count() {
            let e = self.types.get(t);
            let kind = if self.cpp {
                e.kind == Kind::Union
            } else {
                e.kind == Kind::Record || e.kind == Kind::Union
            };
            let opaque = !self.cpp && e.kind == Kind::Record && !e.complete;
            if kind && (e.complete || opaque) && !e.plain {
                self.settle_tag(system, t)?;
            }
            t += 1;
        }
        Ok(())
    }

    fn alias_form(&mut self, system: &mut System, name: &[u8], t: u32) -> Result<(), Fault> {
        self.w(system, b"(deftype ")?;
        self.w(system, name)?;
        self.w(system, b" ")?;
        self.spell(system, t)?;
        self.w(system, b")\n")
    }

    pub(super) fn aliases(&mut self, system: &mut System) -> Result<(), Fault> {
        let a = self.types.aliases();
        let mut k = 0;
        while k < a.len() {
            self.alias_form(system, a[k].2, a[k].1)?;
            k += 1;
        }
        let c = self.types.characters();
        k = 0;
        while self.cpp && k < c.len() {
            self.alias_form(system, c[k].2, c[k].1)?;
            k += 1;
        }
        Ok(())
    }

    fn enum_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        map: u32,
        ty: u32,
        cases: u32,
    ) -> Result<(), Fault> {
        let repr = self.types.plain(ty);
        let mut written = false;
        self.w(system, b"(enum ")?;
        self.w(system, name.get())?;
        self.w(system, b" {")?;
        let mut any = false;
        if map != NO_NODE {
            let mut k = first(system, nodes, map)?;
            while k != NO_NODE {
                let v = next(system, nodes, k)?;
                let skip = match symbol(system, nodes, k)? {
                    Some(s) => s.is(b":cpp/underlying"),
                    None => false,
                };
                written |= skip;
                if !skip {
                    if any {
                        self.w(system, b", ")?;
                    }
                    self.raw(system, nodes, k)?;
                    self.w(system, b" ")?;
                    self.raw(system, nodes, v)?;
                    any = true;
                }
                k = next(system, nodes, v)?;
            }
        }
        if written {
            if any {
                self.w(system, b", ")?;
            }
            self.w(system, b":cpp/fixed true")?;
        }
        self.w(system, b"} ")?;
        self.spell(system, repr)?;
        self.w(system, b" [")?;
        let mut c = first(system, nodes, cases)?;
        let mut n = 0;
        while c != NO_NODE {
            let cname = match symbol(system, nodes, c)? {
                Some(s) => s,
                None => return Err(self.uncovered(&[b"an enumerator without a name"])),
            };
            let value = match self.decls.find(system, &cname)? {
                Some(e) => e.value,
                None => 0,
            };
            let full = cname.get();
            let mut dot = full.len();
            while dot > 0 && full[dot - 1] != b'.' {
                dot -= 1;
            }
            let mut written = Text::new();
            written.put(name.get());
            written.put(b".");
            written.put(&full[dot..]);
            let cap = match Name::from(written.get()) {
                Some(c) => c,
                None => {
                    return Err(Fault::new(
                        b"R010",
                        b"an enumerator's name longer than 260 bytes",
                    ));
                }
            };
            self.decls.add(
                system,
                &Entry {
                    name: cname,
                    cap,
                    meaning: Meaning::Constant,
                    ty,
                    value,
                },
            )?;
            if n > 0 {
                self.w(system, b", ")?;
            }
            self.w(system, &written.get()[name.get().len() + 1..])?;
            self.w(system, b" ")?;
            self.number(system, value as i128)?;
            n += 1;
            let v = next(system, nodes, c)?;
            c = next(system, nodes, v)?;
        }
        self.w(system, b"])\n")
    }

    fn enum_type(&mut self, name: &Name, repr: u32) -> Result<u32, Fault> {
        match self.types.enumeration(name.get(), repr)? {
            Some(t) => Ok(t),
            None => Err(Fault::new(b"R010", b"an enum's name longer than 64 bytes")),
        }
    }

    fn field_alignment(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
    ) -> Result<u64, Fault> {
        let mut aligned = 0u64;
        let mut k = first(system, nodes, map)?;
        while k != NO_NODE {
            let key = match symbol(system, nodes, k)? {
                Some(s) => s,
                None => Name::new(),
            };
            let v = next(system, nodes, k)?;
            if key.is(b":aligned") {
                let a = self.alignment(system, nodes, v)?;
                if a > aligned {
                    aligned = a;
                }
            }
            k = next(system, nodes, v)?;
        }
        Ok(aligned)
    }

    fn field_safety_attributes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
        out: &mut Text,
    ) -> Result<(), Fault> {
        let mut k = first(system, nodes, map)?;
        while k != NO_NODE {
            let v = next(system, nodes, k)?;
            if let Some(key) = symbol(system, nodes, k)? {
                let raw = key.get();
                let word = if raw.starts_with(b":") {
                    &raw[1..]
                } else {
                    raw
                };
                let meta_key: Option<&[u8]> = match word {
                    b"counted_by" | b"__counted_by__" => Some(b"counted-by"),
                    b"sized_by" | b"__sized_by__" => Some(b"sized-by"),
                    b"ended_by" | b"__ended_by__" => Some(b"ended-by"),
                    b"counted_by_or_null" | b"__counted_by_or_null__" => {
                        Some(b"counted-by-or-null")
                    }
                    b"sized_by_or_null" | b"__sized_by_or_null__" => Some(b"sized-by-or-null"),
                    b"owner" | b"gsl/owner" => Some(b"owner"),
                    _ => None,
                };
                if let Some(mk) = meta_key {
                    let mut b = [0u8; 256];
                    if mk == b"owner" {
                        out.put(b", :owner true");
                    } else if let Ok(Some(s)) = symbol(system, nodes, v) {
                        out.put(b", :");
                        out.put(mk);
                        out.put(b" ");
                        out.put(s.get());
                    } else if let Ok(Some(n)) = bytes(system, nodes, v, &mut b)
                        && n > 0
                    {
                        out.put(b", :");
                        out.put(mk);
                        out.put(b" ");
                        out.string(&b[..n]);
                    } else if let Ok(Some(c)) = self.constant_value(system, nodes, v) {
                        out.put(b", :");
                        out.put(mk);
                        out.put(b" ");
                        out.number(c as i64);
                    }
                }
            }
            k = next(system, nodes, v)?;
        }
        Ok(())
    }

    pub(super) fn opaque_records(&mut self, system: &mut System) -> Result<(), Fault> {
        if self.cpp {
            let mut recs = [0u32; 256];
            let mut count = 0;
            let mut overflow = false;
            let mut t = 0;
            while t < self.types.count() {
                let e = self.types.get(t);
                if e.kind == Kind::Record
                    && !e.volatile
                    && !e.atomic
                    && !self.types.declared_before(t)
                    && !self.should_prune_type(t)
                {
                    let mut name = Text::new();
                    self.types.record_name(t, &mut name);
                    let nb = name.get();
                    if !nb.is_empty() && !nb.contains(&b' ') {
                        if count < 256 {
                            recs[count] = t;
                            count += 1;
                        } else {
                            overflow = true;
                        }
                    }
                }
                t += 1;
            }
            if !overflow {
                let mut i = 1;
                while i < count {
                    let key = recs[i];
                    let mut kn = Text::new();
                    self.types.record_name(key, &mut kn);
                    let mut j = i;
                    while j > 0 {
                        let mut prev = Text::new();
                        self.types.record_name(recs[j - 1], &mut prev);
                        if prev.get() > kn.get() {
                            recs[j] = recs[j - 1];
                            j -= 1;
                        } else {
                            break;
                        }
                    }
                    recs[j] = key;
                    i += 1;
                }
                let mut i = 0;
                while i < count {
                    let mut name = Text::new();
                    self.types.record_name(recs[i], &mut name);
                    self.w(system, b"(declare-record ")?;
                    self.w(system, name.get())?;
                    self.w(system, b")\n")?;
                    i += 1;
                }
                return Ok(());
            }
            let mut t = 0;
            while t < self.types.count() {
                let e = self.types.get(t);
                if e.kind == Kind::Record
                    && !e.volatile
                    && !e.atomic
                    && !self.types.declared_before(t)
                    && !self.should_prune_type(t)
                {
                    let mut name = Text::new();
                    self.types.record_name(t, &mut name);
                    let nb = name.get();
                    if !nb.is_empty() && !nb.contains(&b' ') {
                        self.w(system, b"(declare-record ")?;
                        self.w(system, nb)?;
                        self.w(system, b")\n")?;
                    }
                }
                t += 1;
            }
            return Ok(());
        }
        let mut t = 0;
        while t < self.types.count() {
            let e = self.types.get(t);
            if (e.kind == Kind::Record || e.kind == Kind::Union)
                && (!e.complete || e.forward)
                && !e.volatile
                && !e.atomic
                && !self.types.declared_before(t)
                && !self.should_prune_type(t)
            {
                let mut name = Text::new();
                self.types.record_name(t, &mut name);
                let nb = name.get();
                if !nb.is_empty() && !nb.contains(&b' ') {
                    self.w(system, b"(declare-record ")?;
                    self.w(system, nb)?;
                    if !e.complete && e.typedef {
                        self.w(system, b" {:c/typedef true}")?;
                    }
                    self.w(system, b")\n")?;
                }
            }
            t += 1;
        }
        Ok(())
    }

    fn range(&self, t: u32) -> (i128, i128) {
        let e = self.types.get(self.types.plain(t));
        let bits = if e.size >= 16 { 127 } else { e.size * 8 };
        if e.kind == Kind::Bool {
            return (0, 1);
        }
        if e.signed {
            let h = (1i128 << (bits - 1)) - 1;
            (-h - 1, h)
        } else if bits >= 127 {
            (0, i128::MAX)
        } else {
            (0, (1i128 << bits) - 1)
        }
    }

    fn record_attributes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
        packed: &mut bool,
        pack_align: &mut u64,
        aligned: &mut u64,
    ) -> Result<(), Fault> {
        let mut k = first(system, nodes, map)?;
        while k != NO_NODE {
            let key = match symbol(system, nodes, k)? {
                Some(s) => s,
                None => Name::new(),
            };
            let v = next(system, nodes, k)?;
            if key.is(b":packed") {
                let vn = get(system, nodes, v)?;
                if vn.kind == Atom::Boolean
                    || (symbol(system, nodes, v)?.is_some()
                        && self.constant_value(system, nodes, v)?.is_none())
                {
                    *packed = true;
                } else if let Some(a) = self.constant_value(system, nodes, v)? {
                    if a > 0 && (a & (a - 1)) == 0 && a <= 4096 {
                        *pack_align = a as u64;
                    } else {
                        return Err(self.uncovered(&[
                            b"a `#pragma pack` alignment that is not a power of two up to 4096",
                        ]));
                    }
                } else {
                    *packed = true;
                }
            } else if key.is(b":aligned") {
                let a = self.alignment(system, nodes, v)?;
                if a > *aligned {
                    *aligned = a;
                }
            } else if !key.is(b":may_alias")
                && !key.is(b":unused")
                && !key.is(b":designated_init")
                && !key.is(b":no_randomize_layout")
                && !key.is(b":randomize_layout")
                && !key.is(b":btf_type_tag")
                && !key.is(b":cheri_no_subobject_bounds")
                && !key.is(b":cheri_no_provenance")
                && !key.is(b":cheri_subobject_bounds_use_remaining_size")
                && !key.is(b":transparent_union")
                && !self.cpp_record_attribute(&key)
            {
                return Err(self.uncovered(&[b"attribute `", &key.get()[1..], b"` on a record"]));
            }
            k = next(system, nodes, v)?;
        }
        Ok(())
    }

    fn settle_tag(&mut self, system: &mut System, t: u32) -> Result<(), Fault> {
        let e = self.types.get(t);
        let tag = match crate::typing::types::c_tag(e.name.get()) {
            Some((_, tag)) => Name::from(self.types.tag_of(tag)),
            None => None,
        };
        let tag = match tag {
            Some(tag)
                if !cap_common::lisp::forms::is_built_in_type(tag.get())
                    && !cap_common::lisp::forms::is_head(tag.get()) =>
            {
                tag
            }
            _ => return Ok(()),
        };
        if self.types.has_tag_conflict(e.kind, &e.name, tag.get()) {
            return Ok(());
        }
        let free = match self.decls.find(system, &tag)? {
            None => Some(false),
            Some(d) => {
                let named = self.types.get(d.ty);
                match d.meaning {
                    Meaning::Typedef if named.kind == e.kind && named.name == e.name => Some(true),
                    Meaning::Function
                        if !self.decls.marked(system, &tag, false)? || cap_name(&tag) != tag =>
                    {
                        Some(false)
                    }
                    Meaning::Global if d.cap != tag => Some(false),
                    _ => None,
                }
            }
        };
        if let Some(typedef) = free {
            self.types.set_plain(t, typedef);
        }
        Ok(())
    }

    pub(super) fn static_assert(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        let e = child(system, nodes, index, 1)?;
        match self.constant_value(system, nodes, e)? {
            Some(0) => Err(Fault::new(b"X006", b"static assertion failed")),
            Some(_) => Ok(()),
            None if self.cpp => Ok(()),
            None => Err(self.uncovered(&[b"a `_Static_assert` whose condition is not constant"])),
        }
    }
}
