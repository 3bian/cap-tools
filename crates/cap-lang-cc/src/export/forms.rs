// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::export::adapt::{self, Strategy};
use cap_common::export::output::string_byte;
use cap_common::language::Language;
use cap_common::lisp::form_stream::FormStream;
use cap_common::lisp::kind::Kind as Atom;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_infer::text::{Name, Text};

use crate::typing::fault::Fault;
use crate::typing::source::{
    child, first, get, head, is_head, is_map, is_mut_let, is_vector, lisp, lookup, next, symbol,
};

use super::kept::Kept;
use super::{Export, KEPT, TAGS};

impl Export {
    pub fn c_type_name(&mut self, name: &Name) -> Result<Option<(&'static [u8], Name)>, Fault> {
        if let Some((keyword, tag)) = crate::typing::types::c_tag(name.get()) {
            let t = match Name::from(tag) {
                Some(t) => t,
                None => return Err(Fault::new(b"R010", b"a name too long")),
            };
            return Ok(Some((keyword, self.cname(&t)?)));
        }
        let mut k = 0;
        while k < self.tag_count {
            if self.tags[k].0 == *name {
                let keyword = self.tags[k].1;
                return Ok(Some((keyword, self.cname(name)?)));
            }
            k += 1;
        }
        let raw = name.get();
        let mut dot = raw.len();
        while dot > 0 && raw[dot - 1] != b'.' {
            dot -= 1;
        }
        if dot < raw.len() && raw[dot].is_ascii_uppercase() {
            return Ok(Some((b"struct", self.cname(name)?)));
        }
        Ok(None)
    }

    pub fn empty_begins(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<usize, Fault> {
        let n = get(system, nodes, index)?;
        if n.kind != Atom::List {
            return Ok(0);
        }
        let f = first(system, nodes, index)?;
        if f == NO_NODE {
            return Ok(0);
        }
        if let Some(h) = symbol(system, nodes, f)? {
            if h.is(b"begin") && next(system, nodes, f)? == NO_NODE {
                return Ok(1);
            }
            if !(h.is(b"begin")
                || is_mut_let(system, nodes, index)?
                || h.is(b"if")
                || h.is(b"while")
                || h.is(b"loop")
                || h.is(b"switch")
                || h.is(b"case")
                || h.is(b"default")
                || h.is(b"tagbody"))
            {
                return Ok(0);
            }
        }
        let mut total = 0;
        let mut c = next(system, nodes, f)?;
        if symbol(system, nodes, f)? == Name::from(b"loop") {
            return self.empty_begins(system, nodes, c);
        }
        while c != NO_NODE {
            total += self.empty_begins(system, nodes, c)?;
            c = next(system, nodes, c)?;
        }
        Ok(total)
    }

    pub fn form(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        self.depth = 0;
        let h = match head(system, nodes, 0)? {
            Some(h) => h,
            None => return Err(self.uncovered(&[b"a top-level form that is not a list"])),
        };
        let mut w = h.get();
        if w == b"ns" {
            self.classes.template_ordinal = 0;
            self.record_seen = false;
            if self.scanning {
                let map = child(system, nodes, 0, 2)?;
                if map != NO_NODE && is_map(system, nodes, map)? {
                    let lang = lookup(system, nodes, map, b":language")?;
                    if let Some(ls) = symbol(system, nodes, lang)?
                        && (ls.is(b":c") || ls.is(b":c++"))
                    {
                        self.c_or_cpp_ns = true;
                    }
                }
            }
        } else if w == b"record" {
            self.record_seen = true;
        } else if w == b"template" {
            self.classes.template_ordinal += 1;
        }
        if self.scanning {
            let _ = self.places.note(system, nodes, 0).map_err(lisp)?;
            if w == b"record"
                || w == b"union"
                || w == b"variant"
                || w == b"vtable"
                || (w == b"declare-record" && !self.cpp)
                || (w == b"declare-type" && !self.cpp)
            {
                let name = name_at(system, nodes, 0, 1)?;
                self.add_tag(&name, if w == b"union" { b"union" } else { b"struct" })?;
            }
            self.scan_features(system, nodes, 0)?;
            if w == b"def"
                && let Ok(h) = cap_common::export::nodes::def_head(system, nodes, 0)
                && h == b"defconst"
            {
                let name = name_at(system, nodes, 0, 1)?;
                let t = child(system, nodes, 0, 2)?;
                let v = next(system, nodes, t)?;
                self.cpp_enumerator(system, nodes, &name, t, v)?;
            }
            if w == b"import" {
                self.scan_import_types(system, nodes)?;
            }
            if w == b"enum" {
                let name = name_at(system, nodes, 0, 1)?;
                if crate::typing::types::c_tag(name.get()).is_none() {
                    self.add_tag(&name, b"enum")?;
                }
                self.cpp_member_enum(system, nodes)?;
            }
            return Ok(());
        }
        if w == b"def" {
            w = match cap_common::export::nodes::def_head(system, nodes, 0) {
                Ok(h) => h,
                Err(_) => return Err(Fault::new(b"X000", b"a def form that cannot be read")),
            };
        }
        if self.cpp && self.first && self.held {
            self.cpp_switch(system, b"")?;
            if w == b"defn"
                && let Some(space) = self.cpp_item_space(system, nodes, w)?
                && !space.get().is_empty()
            {
                self.place_held(system, &Name::new(), 0)?;
            }
        }
        if self.first
            && self.held
            && !(w == b"record"
                || w == b"union"
                || w == b"loc"
                || w == b"extern"
                || w == b"declare"
                || w == b"defn"
                || crate::typing::cpp::is_marker(w))
        {
            let part = child(system, nodes, 0, 2)?;
            let kept_global = w == b"defglobal" && is_map(system, nodes, part)?;
            if !kept_global {
                self.place_held(system, &Name::new(), 0)?;
            }
        }
        if self.cpp_form(system, nodes, w)? {
            return Ok(());
        }
        match w {
            b"ns" => {
                self.cpp = crate::export::cpp::module(system, nodes)?;
                self.walker.target = if self.cpp { Language::Cpp } else { Language::C };
                if self.first {
                    self.prelude(system)?;
                    if self.cpp {
                        self.cpp_module_header(system, nodes)?;
                    }
                }
                Ok(())
            }
            b"loc" => Ok(()),
            b"import" => {
                if self.first {
                    self.emit_import_forwards(system, nodes)?;
                }
                Ok(())
            }
            b"static-assert" => {
                if self.first {
                    let cond = child(system, nodes, 0, 1)?;
                    let msg = next(system, nodes, cond)?;
                    self.w(
                        system,
                        if self.cpp {
                            b"static_assert("
                        } else {
                            b"_Static_assert("
                        },
                    )?;
                    self.expression(system, nodes, cond)?;
                    if msg != NO_NODE {
                        self.w(system, b", ")?;
                        self.raw(system, nodes, msg)?;
                    } else if !self.cpp {
                        self.w(system, b", \"\"")?;
                    }
                    self.w(system, b");\n")?;
                }
                Ok(())
            }
            b"declare-type" => {
                if self.first {
                    let name = name_at(system, nodes, 0, 1)?;
                    let n = self.cname(&name)?;
                    self.w(system, b"struct ")?;
                    self.w(system, n.get())?;
                    self.w(system, b";\n")?;
                }
                Ok(())
            }
            b"variant" if self.walker.strategy(b"variant") == Strategy::TaggedStructUnion => {
                if self.first {
                    self.c_variant(system, nodes)?;
                }
                Ok(())
            }
            b"vtable"
                if !self.cpp && self.walker.strategy(b"vtable") == Strategy::EmbeddedBaseVtable =>
            {
                if self.first {
                    self.c_vtable(system, nodes)?;
                }
                Ok(())
            }
            b"declare-record" => {
                if self.first {
                    let name = name_at(system, nodes, 0, 1)?;
                    let map = child(system, nodes, 0, 2)?;
                    let typedef = map != NO_NODE
                        && is_map(system, nodes, map)?
                        && lookup(system, nodes, map, b":c/typedef")? != NO_NODE;
                    let n = self.cname(&name)?;
                    self.w(
                        system,
                        if typedef {
                            b"typedef struct "
                        } else {
                            b"struct "
                        },
                    )?;
                    self.w(system, n.get())?;
                    if typedef {
                        self.w(system, b" ")?;
                        self.w(system, n.get())?;
                    }
                    self.w(system, b";\n")?;
                }
                Ok(())
            }
            b"deftype" if self.cpp_typedef(system, nodes)? => Ok(()),
            b"deftype" => self.spelling_alias(system, nodes),
            b"record" | b"union" => {
                if self.first {
                    self.keep_record(system, nodes, w == b"union")?;
                }
                Ok(())
            }
            b"enum" => {
                if self.cpp && self.cpp_member_enum(system, nodes)? {
                    return Ok(());
                }
                let opaque = self.cpp && self.record_seen && self.enum_opaque(system, nodes)?;
                if self.first || opaque {
                    self.enumeration(system, nodes, self.first && opaque)?;
                    self.w(system, b";\n")?;
                }
                Ok(())
            }
            b"defconst" => {
                let late = self.cpp && self.after_function;
                if self.first != late {
                    self.constant(system, nodes)?;
                }
                Ok(())
            }
            b"extern" => {
                if self.first {
                    self.prototype(system, nodes, true)?;
                }
                Ok(())
            }
            b"defglobal" => self.global(system, nodes),
            b"defalias" => {
                if !self.first {
                    self.alias(system, nodes)?;
                }
                Ok(())
            }
            b"defn" => {
                if !self.in_generic_body() {
                    self.after_function = true;
                }
                if self.first {
                    let f = name_at(system, nodes, 0, 1)?;
                    let mut part = child(system, nodes, 0, 2)?;
                    if is_map(system, nodes, part)? {
                        part = next(system, nodes, part)?;
                    }
                    let result = next(system, nodes, part)?;
                    let mut c = next(system, nodes, result)?;
                    let mut places = 0;
                    while c != NO_NODE {
                        places += self.empty_begins(system, nodes, c)?;
                        c = next(system, nodes, c)?;
                    }
                    self.place_held(system, &f, places)?;
                    if self.late_count > 0
                        && (self.names_late_instance(system, nodes, part)?
                            || self.names_late_instance(system, nodes, result)?)
                    {
                        return Ok(());
                    }
                    if self.cpp
                        && (self.names_member_type(system, nodes, part)?
                            || self.names_member_type(system, nodes, result)?)
                    {
                        return Ok(());
                    }
                    self.prototype(system, nodes, false)
                } else {
                    self.defun(system, nodes)
                }
            }
            b"declare" => Ok(()),
            _ => self.other_form(system, nodes, w),
        }
    }

    pub fn next_static(&mut self, system: &mut System) -> Result<(), Fault> {
        let i = self.next_static_index();
        if i == KEPT {
            return self.w(system, b";");
        }
        self.next_kept = i + 1;
        let k = self.kept[i];
        let mut copy = [0u8; 4096];
        let n = if k.length > 4096 { 4096 } else { k.length };
        copy[..n].copy_from_slice(&self.arena[k.start..k.start + n]);
        self.w(system, &copy[..n])
    }

    pub fn other_form(
        &mut self,
        _system: &mut System,
        _nodes: &mut Nodes,
        w: &[u8],
    ) -> Result<(), Fault> {
        Err(self.uncovered(&[b"top-level `", w, b"`"]))
    }

    pub fn place_held(
        &mut self,
        system: &mut System,
        f: &Name,
        places: usize,
    ) -> Result<(), Fault> {
        if !self.held {
            return Ok(());
        }
        self.held = false;
        let mark = held();
        let mut count = 0;
        let mut i = 0;
        while i < self.kept_count {
            let k = self.kept[i];
            if !k.local.is_empty() && (k.name == mark || (k.name == *f && !f.is_empty())) {
                count += 1;
            }
            i += 1;
        }
        let inside = !f.is_empty() && count <= places;
        let mut i = 0;
        while i < self.kept_count {
            if self.kept[i].name == mark {
                if inside {
                    self.kept[i].name = *f;
                } else {
                    let k = self.kept[i];
                    let mut copy = [0u8; 4096];
                    let n = if k.length > 4096 { 4096 } else { k.length };
                    copy[..n].copy_from_slice(&self.arena[k.start..k.start + n]);
                    self.w(system, &copy[..n])?;
                    self.kept[i].name = Name::new();
                }
            }
            i += 1;
        }
        Ok(())
    }

    fn add_tag(&mut self, name: &Name, keyword: &'static [u8]) -> Result<(), Fault> {
        let mut k = 0;
        while k < self.tag_count {
            if self.tags[k].0 == *name {
                return Ok(());
            }
            k += 1;
        }
        if self.tag_count == TAGS {
            return Err(Fault::new(b"R010", b"more than 1024 records and unions"));
        }
        self.tags[self.tag_count] = (*name, keyword);
        self.tag_count += 1;
        Ok(())
    }

    fn alias(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let mut part = child(system, nodes, 0, 2)?;
        let mut weak = false;
        if is_map(system, nodes, part)? {
            weak = lookup(system, nodes, part, b":weak")? != NO_NODE;
            part = next(system, nodes, part)?;
        }
        let target = match symbol(system, nodes, part)? {
            Some(s) => s,
            None => return Err(self.uncovered(&[b"a `defalias` without a target"])),
        };
        let mut i = 0;
        let mut found = KEPT;
        while i < self.prototype_count {
            if self.prototypes[i].name == target {
                found = i;
            }
            i += 1;
        }
        if found == KEPT {
            return Err(self.uncovered(&[
                b"an alias of `",
                target.get(),
                b"`, not a function of this file",
            ]));
        }
        let p = self.prototypes[found];
        let tc = self.cname(&target)?;
        let hc = self.cname(&name)?;
        let text = &self.arena[p.start..p.start + p.length];
        let mut out = Text::new();
        let t = tc.get();
        let mut at = 0;
        let mut done = false;
        while at < text.len() {
            if !done
                && at + t.len() < text.len()
                && &text[at..at + t.len()] == t
                && text[at + t.len()] == b'('
                && (at == 0 || !word(text[at - 1]))
            {
                out.put(hc.get());
                at += t.len();
                done = true;
            } else {
                out.put(&text[at..at + 1]);
                at += 1;
            }
        }
        self.w(system, out.get())?;
        self.w(system, b" __attribute__((")?;
        if weak {
            self.w(system, b"weak, ")?;
        }
        self.w(system, b"alias(\"")?;
        self.w(system, tc.get())?;
        self.w(system, b"\")));\n")
    }

    fn c_variant(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let mut part = child(system, nodes, 0, 2)?;
        if is_map(system, nodes, part)? {
            part = next(system, nodes, part)?;
        }
        if !is_vector(system, nodes, part)? {
            return Err(self.uncovered(&[b"a `variant` without alternatives"]));
        }
        self.add_tag(&name, b"struct")?;
        let cname = self.cname(&name)?;
        let mut buf = [0u8; 2048];
        let mut len = 0usize;
        let mut spans = [(0usize, 0usize); 64];
        let mut count = 0usize;
        let mut any_payload = false;
        let mut at = first(system, nodes, part)?;
        while at != NO_NODE && count < 64 {
            let fields = next(system, nodes, at)?;
            if let Some(cs) = symbol(system, nodes, at)? {
                let cc = self.cname(&cs)?;
                let bytes = cc.get();
                if len + bytes.len() <= buf.len() {
                    buf[len..len + bytes.len()].copy_from_slice(bytes);
                    spans[count] = (len, len + bytes.len());
                    len += bytes.len();
                    count += 1;
                }
                if self.variant_case_count < 64 {
                    let mut full = Text::new();
                    full.put(cname.get());
                    full.put(b"_");
                    full.put(bytes);
                    if let Some(qn) = Name::from(full.get()) {
                        self.variant_cases[self.variant_case_count] = (cs, qn);
                        self.variant_case_count += 1;
                    }
                }
            }
            if fields != NO_NODE
                && is_vector(system, nodes, fields)?
                && first(system, nodes, fields)? != NO_NODE
            {
                any_payload = true;
            }
            at = if fields != NO_NODE
                && (is_vector(system, nodes, fields)? || is_map(system, nodes, fields)?)
            {
                next(system, nodes, fields)?
            } else {
                fields
            };
        }
        self.write_walker_origin(system, b"variant")?;
        let mut slices: [&[u8]; 64] = [b""; 64];
        let mut i = 0;
        while i < count {
            slices[i] = &buf[spans[i].0..spans[i].1];
            i += 1;
        }
        if !self.capture
            && let Err(e) = adapt::emit_c_tagged_variant_header(
                system,
                &mut self.out,
                cname.get(),
                &slices[..count],
            )
        {
            return Err(Fault::window(e));
        }
        self.w(system, b"typedef struct ")?;
        self.w(system, cname.get())?;
        self.w(system, b" {\n    ")?;
        self.w(system, cname.get())?;
        self.w(system, b"_tag tag;\n")?;
        if any_payload {
            self.w(system, b"    union {\n")?;
            let mut at = first(system, nodes, part)?;
            while at != NO_NODE {
                let fields = next(system, nodes, at)?;
                if fields != NO_NODE
                    && is_vector(system, nodes, fields)?
                    && first(system, nodes, fields)? != NO_NODE
                    && let Some(cs) = symbol(system, nodes, at)?
                {
                    let cc = self.cname(&cs)?;
                    self.w(system, b"        struct {")?;
                    let mut f = first(system, nodes, fields)?;
                    while f != NO_NODE {
                        let ft = next(system, nodes, f)?;
                        let mut fd = Text::new();
                        if let Some(fn_sym) = symbol(system, nodes, f)? {
                            let fc = self.cname(&fn_sym)?;
                            if !fc.get().is_empty() && fc.get()[0].is_ascii_digit() {
                                fd.put(b"_");
                            }
                            fd.put(fc.get());
                        } else {
                            fd.put(b"_f");
                        }
                        self.w(system, b" ")?;
                        self.declare(system, nodes, ft, &fd)?;
                        self.w(system, b";")?;
                        let mut after = next(system, nodes, ft)?;
                        if is_map(system, nodes, after)? {
                            after = next(system, nodes, after)?;
                        }
                        f = after;
                    }
                    self.w(system, b" } ")?;
                    self.w(system, cc.get())?;
                    self.w(system, b";\n")?;
                }
                at = if fields != NO_NODE
                    && (is_vector(system, nodes, fields)? || is_map(system, nodes, fields)?)
                {
                    next(system, nodes, fields)?
                } else {
                    fields
                };
            }
            self.w(system, b"    } data;\n")?;
        }
        self.w(system, b"} ")?;
        self.w(system, cname.get())?;
        self.w(system, b";\n")
    }

    fn c_vtable(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let mut part = child(system, nodes, 0, 2)?;
        if is_map(system, nodes, part)? {
            part = next(system, nodes, part)?;
        }
        self.add_tag(&name, b"struct")?;
        let cname = self.cname(&name)?;
        self.write_walker_origin(system, b"vtable")?;
        self.w(system, b"typedef struct ")?;
        self.w(system, cname.get())?;
        self.w(system, b" {")?;
        if part != NO_NODE && is_vector(system, nodes, part)? {
            let mut s = first(system, nodes, part)?;
            let mut idx = 0i64;
            while s != NO_NODE {
                let mut slot_name = Text::new();
                if let Some(sn) = symbol(system, nodes, s)? {
                    let sc = self.cname(&sn)?;
                    slot_name.put(sc.get());
                } else {
                    slot_name.put(b"slot_");
                    slot_name.number(idx);
                }
                self.w(system, b" void (*")?;
                self.w(system, slot_name.get())?;
                self.w(system, b")(void *);")?;
                let nxt = next(system, nodes, s)?;
                s = if nxt != NO_NODE
                    && (is_map(system, nodes, nxt)? || head(system, nodes, nxt)?.is_some())
                {
                    next(system, nodes, nxt)?
                } else {
                    nxt
                };
                idx += 1;
            }
        }
        self.w(system, b" } ")?;
        self.w(system, cname.get())?;
        self.w(system, b";\n")
    }

    fn constant(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let t = child(system, nodes, 0, 2)?;
        let v = next(system, nodes, t)?;
        if self.cpp && self.cpp_enumerator(system, nodes, &name, t, v)? {
            return Ok(());
        }
        if self.cpp {
            self.w(system, b"constexpr ")?;
            let mut d = Text::new();
            let c = self.cname(&name)?;
            d.put(c.get());
            self.declare(system, nodes, t, &d)?;
            self.w(system, b" = ")?;
            self.expression(system, nodes, v)?;
            return self.w(system, b";\n");
        }
        if let Some(s) = symbol(system, nodes, t)?
            && s.is(b"i32")
        {
            self.w(system, b"enum { ")?;
            self.write_name(system, &name)?;
            self.w(system, b" = ")?;
            self.expression(system, nodes, v)?;
            return self.w(system, b" };\n");
        }
        self.w(system, b"static const ")?;
        let mut d = Text::new();
        let c = self.cname(&name)?;
        d.put(c.get());
        self.declare(system, nodes, t, &d)?;
        self.w(system, b" = ")?;
        self.expression(system, nodes, v)?;
        self.w(system, b";\n")
    }

    fn defun(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let mut part = child(system, nodes, 0, 2)?;
        let mut map = NO_NODE;
        if is_map(system, nodes, part)? {
            map = part;
            part = next(system, nodes, part)?;
        }
        let params = part;
        let result = next(system, nodes, params)?;
        let body = next(system, nodes, result)?;
        self.function = name;
        self.flat = NO_NODE;
        self.deferred_count = 0;
        self.flat_binding_count = 0;
        self.bound_count = 0;
        self.param_count = 0;
        self.rename_count = 0;
        self.slice_count = 0;
        if !self.cpp {
            self.lease_count = 0;
        }
        let mut p = first(system, nodes, params)?;
        while p != NO_NODE {
            let t = next(system, nodes, p)?;
            if let Some(s) = symbol(system, nodes, p)? {
                if self.param_count < 64 {
                    self.params[self.param_count] = s;
                    self.param_count += 1;
                }
                if !self.cpp
                    && self.lease_count < 64
                    && let Some(th) = head(system, nodes, t)?
                    && (th.is(b"lease") || th.is(b"own") || th.is(b"ptr"))
                {
                    self.leases[self.lease_count] = s;
                    self.lease_count += 1;
                }
                if !self.c_or_cpp_ns && self.slice_count < 32 {
                    let is_sl = match symbol(system, nodes, t)? {
                        Some(ts) => ts.is(b"str"),
                        None => match head(system, nodes, t)? {
                            Some(th) => th.is(b"slice") || th.is(b"slice-mut") || th.is(b"str"),
                            None => false,
                        },
                    };
                    if is_sl {
                        self.slices[self.slice_count] = s;
                        self.slice_count += 1;
                    }
                }
            }
            let mut after = next(system, nodes, t)?;
            if is_map(system, nodes, after)? {
                after = next(system, nodes, after)?;
            }
            p = after;
        }
        self.cpp_linkage(system, nodes, &name, map)?;
        if self.attributes(system, nodes, map, false)? {
            self.w(system, b" ")?;
        }
        let variadic = map != NO_NODE && lookup(system, nodes, map, b":variadic")? != NO_NODE;
        self.attributes(system, nodes, map, true)?;
        self.signature(system, nodes, &name, params, result, variadic)?;
        self.cpp_trailing_clause(system, nodes)?;
        self.w(system, b" {\n")?;
        let mut statics = 0;
        let mut i = 0;
        while i < self.kept_count {
            if self.kept[i].name == name && !self.kept[i].local.is_empty() {
                statics += 1;
            }
            i += 1;
        }
        let mut places = 0;
        let mut c = body;
        while c != NO_NODE {
            places += self.empty_begins(system, nodes, c)?;
            c = next(system, nodes, c)?;
        }
        self.next_kept = 0;
        self.statics_at_places = statics > 0 && places >= statics;
        if statics > 0 && !self.statics_at_places {
            while self.next_static_index() < KEPT {
                self.next_static(system)?;
                self.w(system, b"\n")?;
            }
        }
        let returns = match symbol(system, nodes, result)? {
            Some(s) => !s.is(b"unit") && !s.is(b"never") && !s.is(b"void"),
            None => true,
        };
        let saved_volatiles = self.volatile_count;
        self.items(system, nodes, body, true, returns)?;
        self.volatile_count = saved_volatiles;
        self.w(system, b"}\n")?;
        self.function = Name::new();
        self.statics_at_places = false;
        Ok(())
    }

    fn emit_import_forwards(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<(), Fault> {
        let vec = child(system, nodes, 0, 2)?;
        if vec == NO_NODE || !is_vector(system, nodes, vec)? {
            return Ok(());
        }
        let mut c = first(system, nodes, vec)?;
        while c != NO_NODE {
            if let Some(s) = symbol(system, nodes, c)? {
                let mut target = s;
                let nx = next(system, nodes, c)?;
                if nx != NO_NODE
                    && let Some(kw) = symbol(system, nodes, nx)?
                    && kw.is(b":as")
                {
                    let alias = next(system, nodes, nx)?;
                    if alias != NO_NODE
                        && let Some(a_sym) = symbol(system, nodes, alias)?
                    {
                        target = a_sym;
                        c = next(system, nodes, alias)?;
                    } else {
                        c = next(system, nodes, nx)?;
                    }
                } else {
                    c = nx;
                }
                let raw = target.get();
                let mut dot = raw.len();
                while dot > 0 && raw[dot - 1] != b'.' {
                    dot -= 1;
                }
                if Export::is_pascal_type(&raw[dot..]) {
                    let cn = self.cname(&target)?;
                    self.w(system, b"struct ")?;
                    self.w(system, cn.get())?;
                    self.w(system, b" { unsigned char _opaque; };\n")?;
                } else if Export::is_all_caps_const(&raw[dot..]) {
                    let cn = self.cname(&target)?;
                    self.w(system, b"extern const unsigned long ")?;
                    self.w(system, cn.get())?;
                    self.w(system, b";\n")?;
                }
            } else {
                c = next(system, nodes, c)?;
            }
        }
        Ok(())
    }

    fn enum_opaque(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<bool, Fault> {
        let map = child(system, nodes, 0, 2)?;
        if !is_map(system, nodes, map)? {
            return Ok(false);
        }
        Ok(lookup(system, nodes, map, b":cpp/scoped")? != NO_NODE
            || lookup(system, nodes, map, b":cpp/fixed")? != NO_NODE)
    }

    pub(crate) fn enumeration(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head_only: bool,
    ) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let mut part = child(system, nodes, 0, 2)?;
        let mut scoped = false;
        let mut fixed = false;
        if is_map(system, nodes, part)? {
            scoped = lookup(system, nodes, part, b":cpp/scoped")? != NO_NODE;
            fixed = lookup(system, nodes, part, b":cpp/fixed")? != NO_NODE;
            part = next(system, nodes, part)?;
        }
        let mut repr = NO_NODE;
        if part != NO_NODE && !is_vector(system, nodes, part)? {
            repr = part;
            part = next(system, nodes, part)?;
        }
        let tag = match crate::typing::types::c_tag(name.get()) {
            Some((_, t)) => Name::from(t),
            None => {
                let n = name.get();
                let mut dot = n.len();
                while dot > 0 && n[dot - 1] != b'.' {
                    dot -= 1;
                }
                Name::from(&n[dot..])
            }
        };
        let tag = match tag {
            Some(t) => self.cname(&t)?,
            None => return Err(Fault::new(b"R010", b"a name too long")),
        };
        if !is_vector(system, nodes, part)? {
            return Err(self.uncovered(&[b"an `enum` without its constants"]));
        }
        self.w(system, b"enum ")?;
        if scoped {
            self.w(system, b"class ")?;
        }
        self.w(system, tag.get())?;
        if fixed && repr != NO_NODE {
            self.w(system, b" : ")?;
            self.declare(system, nodes, repr, &Text::new())?;
        }
        if head_only {
            return Ok(());
        }
        self.w(system, b" {")?;
        let mut has_dot = false;
        let mut ni = 0;
        let nb = name.get();
        while ni < nb.len() {
            if nb[ni] == b'.' {
                has_dot = true;
                break;
            }
            ni += 1;
        }
        let prefix_enum = repr != NO_NODE && !scoped && !fixed && !has_dot;
        let mut c = first(system, nodes, part)?;
        while c != NO_NODE {
            let constant = match symbol(system, nodes, c)? {
                Some(n) => n,
                None => return Err(self.uncovered(&[b"an enumerator without a name"])),
            };
            let v = next(system, nodes, c)?;
            self.w(system, b" ")?;
            if prefix_enum {
                self.w(system, tag.get())?;
                self.w(system, b"_")?;
            }
            self.write_name(system, &constant)?;
            let implicit = match symbol(system, nodes, v)? {
                Some(u) => u.is(b"_"),
                None => false,
            };
            if !implicit {
                self.w(system, b" = ")?;
                self.expression(system, nodes, v)?;
            }
            self.w(system, b",")?;
            c = next(system, nodes, v)?;
        }
        self.w(system, b" }")
    }

    fn global(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let mut part = child(system, nodes, 0, 2)?;
        let mut map = NO_NODE;
        if is_map(system, nodes, part)? {
            map = part;
            part = next(system, nodes, part)?;
        }
        let t = part;
        let init = next(system, nodes, t)?;
        let w = name.get();
        let string = w.len() > 4 && &w[..4] == b"str." && map != NO_NODE;
        let mut dot = 0;
        while dot < w.len() && w[dot] != b'.' {
            dot += 1;
        }
        let local = !string
            && dot > 0
            && dot < w.len()
            && map != NO_NODE
            && lookup(system, nodes, map, b":static")? != NO_NODE;
        if string {
            if self.first {
                return self.keep_string(system, nodes, &name, init);
            }
            return Ok(());
        }
        if local {
            if self.first {
                self.pending = self.const_mask(system, nodes, map, b":cpp/const")?;
                let r = self.keep_static(system, nodes, &name, dot, t, init);
                self.pending = 0;
                return r;
            }
            return Ok(());
        }
        if !self.in_generic_body() {
            self.after_function = true;
        }
        if self.first {
            if t != NO_NODE
                && is_head(system, nodes, t, b"volatile")?
                && self.volatile_count < self.volatiles.len()
            {
                self.volatiles[self.volatile_count] = name;
                self.volatile_count += 1;
            }
            return Ok(());
        }
        self.attributes(system, nodes, map, true)?;
        let mut d = Text::new();
        let c = self.cname(&name)?;
        d.put(c.get());
        self.pending = self.const_mask(system, nodes, map, b":cpp/const")?;
        let r = self.declare(system, nodes, t, &d);
        self.pending = 0;
        r?;
        self.attributes(system, nodes, map, false)?;
        if self.cpp
            && symbol(system, nodes, t)?.is_some()
            && is_head(system, nodes, init, b"make")?
            && child(system, nodes, init, 2)? == NO_NODE
        {
            return self.w(system, b";\n");
        }
        let name_node = child(system, nodes, 0, 1)?;
        let is_const = is_head(system, nodes, name_node, b"meta")?
            || (map != NO_NODE && lookup(system, nodes, map, b":const")? != NO_NODE);
        if !is_const && is_head(system, nodes, init, b"repeat")? {
            let val = child(system, nodes, init, 2)?;
            if self.is_zero_expr(system, nodes, val)? {
                return self.w(system, b";\n");
            }
        }
        self.w(system, b" = ")?;
        self.initializer(system, nodes, init)?;
        self.w(system, b";\n")
    }

    fn is_all_caps_const(name: &[u8]) -> bool {
        if name.is_empty() || !name[0].is_ascii_uppercase() {
            return false;
        }
        let mut i = 1;
        while i < name.len() {
            let b = name[i];
            if !(b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') {
                return false;
            }
            i += 1;
        }
        true
    }

    fn is_pascal_type(name: &[u8]) -> bool {
        if name.len() < 2 || !name[0].is_ascii_uppercase() {
            return false;
        }
        let mut i = 1;
        while i < name.len() {
            if name[i].is_ascii_lowercase() {
                return true;
            }
            i += 1;
        }
        false
    }

    pub(crate) fn is_tag(&self, name: &[u8]) -> bool {
        let mut k = 0;
        while k < self.tag_count {
            if self.tags[k].0.get() == name {
                return true;
            }
            k += 1;
        }
        false
    }

    fn keep_record(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        union: bool,
    ) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let saved = self.capture_start();
        let r = self.record(system, nodes, union);
        let range = self.capture_end(saved);
        r?;
        if self.kept_count == KEPT {
            return Err(Fault::new(
                b"R010",
                b"more than 1024 string literals and static locals",
            ));
        }
        self.kept[self.kept_count] = Kept {
            name: held(),
            local: name,
            start: range.0,
            length: range.1 - range.0,
        };
        self.kept_count += 1;
        self.held = true;
        Ok(())
    }

    fn keep_static(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        dot: usize,
        t: u32,
        init: u32,
    ) -> Result<(), Fault> {
        let w = name.get();
        let f = match Name::from(&w[..dot]) {
            Some(n) => n,
            None => return Err(Fault::new(b"R010", b"a name too long")),
        };
        let l = match Name::from(&w[dot + 1..]) {
            Some(n) => n,
            None => return Err(Fault::new(b"R010", b"a name too long")),
        };
        let saved = self.capture_start();
        let mut d = Text::new();
        d.put(l.get());
        let mut r = self.w(system, b"static ");
        if r.is_ok() {
            r = self.declare(system, nodes, t, &d);
        }
        if r.is_ok() {
            r = self.w(system, b" = ");
        }
        if r.is_ok() {
            r = self.initializer(system, nodes, init);
        }
        if r.is_ok() {
            r = self.w(system, b";");
        }
        let range = self.capture_end(saved);
        r?;
        if self.kept_count == KEPT {
            return Err(Fault::new(
                b"R010",
                b"more than 1024 string literals and static locals",
            ));
        }
        self.kept[self.kept_count] = Kept {
            name: f,
            local: l,
            start: range.0,
            length: range.1 - range.0,
        };
        self.kept_count += 1;
        Ok(())
    }

    fn keep_string(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        init: u32,
    ) -> Result<(), Fault> {
        if !is_head(system, nodes, init, b"make")? {
            return Err(self.uncovered(&[b"a string global that is not `make`"]));
        }
        let saved = self.capture_start();
        let mut b = child(system, nodes, init, 2)?;
        let mut r = Ok(());
        while b != NO_NODE {
            let next_b = next(system, nodes, b)?;
            let n = get(system, nodes, b)?;
            if n.kind != Atom::Integer {
                r = Err(self.uncovered(&[b"a string global of values that are not bytes"]));
                break;
            }
            let v = match crate::typing::source::literal(system, nodes, b)? {
                Some(v) => v,
                None => 0,
            };
            if next_b != NO_NODE {
                let mut esc = [0u8; 4];
                let k = string_byte(Language::C, v as u8, &mut esc);
                if let Err(e) = self.w(system, &esc[..k]) {
                    r = Err(e);
                    break;
                }
            }
            b = next_b;
        }
        let range = self.capture_end(saved);
        r?;
        if self.kept_count == KEPT {
            return Err(Fault::new(
                b"R010",
                b"more than 1024 string literals and static locals",
            ));
        }
        self.kept[self.kept_count] = Kept {
            name: *name,
            local: Name::new(),
            start: range.0,
            length: range.1 - range.0,
        };
        self.kept_count += 1;
        Ok(())
    }

    fn next_static_index(&self) -> usize {
        let mut i = self.next_kept;
        while i < self.kept_count {
            if self.kept[i].name == self.function && !self.kept[i].local.is_empty() {
                return i;
            }
            i += 1;
        }
        KEPT
    }

    fn prelude(&mut self, system: &mut System) -> Result<(), Fault> {
        self.w(
            system,
            b"/* Exported from Cap LISP by cap-lang-cc export. */\n",
        )?;
        if self.cpp {
            self.w(
                system,
                b"#if __has_include(<memory>)\n#include <memory>\n#include <utility>\n#endif\n#if __has_include(<typeinfo>)\n#include <typeinfo>\n#endif\n",
            )?;
            if self.uses_type_traits {
                self.w(
                    system,
                    b"#if __has_include(<type_traits>)\n#include <type_traits>\n#endif\n",
                )?;
            }
            if self.uses_concepts {
                self.w(
                    system,
                    b"#if __has_include(<concepts>)\n#include <concepts>\n#endif\n",
                )?;
            }
            if self.uses_coroutines {
                self.w(
                    system,
                    b"#if __has_include(<coroutine>)\n#include <coroutine>\n#endif\n",
                )?;
            }
            if self.uses_str {
                self.w(
                    system,
                    b"typedef struct { const unsigned char *ptr; unsigned long len; } cap_str;\n",
                )?;
            }
        } else {
            if self.uses_complex {
                self.w(
                    system,
                    b"#if __has_include(<complex.h>)\n#include <complex.h>\n#endif\n#ifndef _Complex_I\n#define _Complex_I 1.0fi\n#endif\n",
                )?;
            }
            if self.uses_setjmp {
                self.w(
                    system,
                    b"#if __has_include(<setjmp.h>)\n#include <setjmp.h>\n#else\nextern int setjmp(void *);\nextern void longjmp(void *, int);\n#endif\n",
                )?;
            }
            if self.uses_fenv {
                self.w(
                    system,
                    b"#if __has_include(<fenv.h>)\n#include <fenv.h>\n#endif\n",
                )?;
            }
            if self.uses_stdarg {
                self.w(
                    system,
                    b"#if __has_include(<stdarg.h>)\n#include <stdarg.h>\n#endif\n",
                )?;
            }
            if self.uses_str {
                self.w(
                    system,
                    b"typedef struct { const unsigned char *ptr; unsigned long len; } cap_str;\n",
                )?;
            }
            if self.uses_cap_attrs {
                self.w(
                    system,
                    b"#if (defined(__STDC_VERSION__) && __STDC_VERSION__ >= 202311L) || defined(__CAP__)\n\
                      #define CAP_OWN [[cap::own]]\n\
                      #define CAP_LEASE_READ [[cap::lease(read)]]\n\
                      #define CAP_LEASE_WRITE [[cap::lease(write)]]\n\
                      #else\n\
                      #define CAP_OWN\n\
                      #define CAP_LEASE_READ\n\
                      #define CAP_LEASE_WRITE\n\
                      #endif\n",
                )?;
            }
        }
        if self.long == 8 {
            self.w(
                system,
                b"typedef unsigned long size_t;\ntypedef long ptrdiff_t;\n",
            )
        } else {
            self.w(
                system,
                b"typedef unsigned int size_t;\ntypedef int ptrdiff_t;\n",
            )
        }
    }

    fn record(&mut self, system: &mut System, nodes: &mut Nodes, union: bool) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let mut part = child(system, nodes, 0, 2)?;
        let mut packed = false;
        let mut pack_n = NO_NODE;
        let mut align = NO_NODE;
        let mut typedef = false;
        let mut bases = NO_NODE;
        let mut single_base = NO_NODE;
        if is_map(system, nodes, part)? {
            let p = lookup(system, nodes, part, b":packed")?;
            if p != NO_NODE {
                if get(system, nodes, p)?.kind == Atom::Integer {
                    pack_n = p;
                } else {
                    packed = true;
                }
            }
            let pk = lookup(system, nodes, part, b":pack")?;
            if pk != NO_NODE {
                pack_n = pk;
            }
            align = lookup(system, nodes, part, b":align")?;
            typedef = lookup(system, nodes, part, b":c/typedef")? != NO_NODE;
            bases = lookup(system, nodes, part, b":bases")?;
            single_base = lookup(system, nodes, part, b":base")?;
            part = next(system, nodes, part)?;
        }
        self.add_tag(&name, if union { b"union" } else { b"struct" })?;
        let (keyword, tag) = match self.c_type_name(&name)? {
            Some(k) => k,
            None => return Err(Fault::new(b"R010", b"a record not kept")),
        };
        if pack_n != NO_NODE {
            self.w(system, b"#pragma pack(push, ")?;
            self.raw(system, nodes, pack_n)?;
            self.w(system, b")\n")?;
        }
        self.w(system, keyword)?;
        self.w(system, b" ")?;
        self.w(system, tag.get())?;
        self.w(system, b" {")?;
        if !self.cpp && !union {
            if single_base != NO_NODE
                && let Some(bs) = symbol(system, nodes, single_base)?
            {
                let bc = self.cname(&bs)?;
                self.w(system, b" struct ")?;
                self.w(system, bc.get())?;
                self.w(system, b" __base_")?;
                self.w(system, bc.get())?;
                self.w(system, b";")?;
            }
            if bases != NO_NODE && is_vector(system, nodes, bases)? {
                let mut b_item = first(system, nodes, bases)?;
                while b_item != NO_NODE {
                    let b_sym = if let Some(s) = symbol(system, nodes, b_item)? {
                        Some(s)
                    } else if is_map(system, nodes, b_item)? {
                        let bt = lookup(system, nodes, b_item, b":type")?;
                        symbol(system, nodes, bt)?
                    } else {
                        let b0 = first(system, nodes, b_item)?;
                        symbol(system, nodes, b0)?
                    };
                    if let Some(bs) = b_sym {
                        let bc = self.cname(&bs)?;
                        self.w(system, b" struct ")?;
                        self.w(system, bc.get())?;
                        self.w(system, b" __base_")?;
                        self.w(system, bc.get())?;
                        self.w(system, b";")?;
                    }
                    b_item = next(system, nodes, b_item)?;
                }
            }
        }
        let mut f = first(system, nodes, part)?;
        while f != NO_NODE {
            let t = next(system, nodes, f)?;
            let mut d = Text::new();
            let fname = match symbol(system, nodes, f)? {
                Some(s) => s,
                None => return Err(self.uncovered(&[b"a field without a name"])),
            };
            let fc = self.cname(&fname)?;
            d.put(fc.get());
            self.w(system, b" ")?;
            let map = next(system, nodes, t)?;
            self.pending = self.const_mask(system, nodes, map, b":cpp/const")?;
            let r = self.declare(system, nodes, t, &d);
            self.pending = 0;
            r?;
            self.w(system, b";")?;
            let mut after = next(system, nodes, t)?;
            if is_map(system, nodes, after)? {
                after = next(system, nodes, after)?;
            }
            f = after;
        }
        self.w(system, b" }")?;
        if packed || align != NO_NODE {
            self.w(system, b" __attribute__((")?;
            if packed {
                self.w(system, b"packed")?;
            }
            if align != NO_NODE {
                if packed {
                    self.w(system, b", ")?;
                }
                self.w(system, b"aligned(")?;
                self.raw(system, nodes, align)?;
                self.w(system, b")")?;
            }
            self.w(system, b"))")?;
        }
        self.w(system, b";\n")?;
        if pack_n != NO_NODE {
            self.w(system, b"#pragma pack(pop)\n")?;
        }
        if typedef {
            self.w(system, b"typedef ")?;
            self.w(system, keyword)?;
            self.w(system, b" ")?;
            self.w(system, tag.get())?;
            self.w(system, b" ")?;
            self.w(system, tag.get())?;
            self.w(system, b";\n")?;
        }
        Ok(())
    }

    fn scan_features(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        if index == NO_NODE {
            return Ok(());
        }
        if let Some(s) = symbol(system, nodes, index)? {
            let w = s.get();
            if w == b"complex"
                || w == b"imaginary"
                || w == b"complex-make"
                || w == b"complex-real"
                || w == b"complex-imag"
                || w == b"complex-conj"
                || w == b"complex-abs"
            {
                self.uses_complex = true;
            } else if w == b"setjmp" || w == b"longjmp" || w == b"jmp-buf" {
                self.uses_setjmp = true;
            } else if w == b"fe-get-round"
                || w == b"fe-set-round"
                || w == b"fe-test-except"
                || w == b"fe-clear-except"
            {
                self.uses_fenv = true;
            } else if w == b"va-start"
                || w == b"va-arg"
                || w == b"va-copy"
                || w == b"va-end"
                || w == b"va-list"
            {
                self.uses_stdarg = true;
            } else if w == b"own" || w == b"lease" {
                self.uses_cap_attrs = true;
            } else if w == b"std.is_integral_v"
                || w == b"std.is_signed_v"
                || w == b"std.is_floating_point_v"
                || w == b"std.declval"
            {
                self.uses_type_traits = true;
            } else if w == b"std.convertible_to" || w == b"satisfies" {
                self.uses_concepts = true;
            } else if w == b"co-await"
                || w == b"co-yield"
                || w == b"co-return"
                || w == b"coro-handle"
                || w == b"coro-resume"
                || w == b"coro-destroy"
                || w == b"coro-done?"
                || w == b"coro-promise"
                || w == b"std.suspend_always"
                || w == b"std.suspend_never"
                || w == b"std.coroutine_handle"
            {
                self.uses_coroutines = true;
            } else if !self.c_or_cpp_ns
                && (w == b"str"
                    || w == b"bytes"
                    || w == b"byte-array"
                    || w == b"subslice"
                    || w == b"slice"
                    || w == b"include-bytes")
            {
                self.uses_str = true;
            }
            return Ok(());
        }
        let n = get(system, nodes, index)?;
        if !self.c_or_cpp_ns && (n.kind == Atom::Bytes || n.kind == Atom::Text) {
            self.uses_str = true;
            return Ok(());
        }
        if n.kind != Atom::List || is_map(system, nodes, index)? {
            return Ok(());
        }
        if let Some(h) = head(system, nodes, index)?
            && (h.is(b"loc") || h.is(b"ns") || h.is(b"import"))
        {
            return Ok(());
        }
        let mut c = n.first;
        while c != NO_NODE {
            self.scan_features(system, nodes, c)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    fn scan_import_types(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let vec = child(system, nodes, 0, 2)?;
        if vec == NO_NODE || !is_vector(system, nodes, vec)? {
            return Ok(());
        }
        let mut c = first(system, nodes, vec)?;
        while c != NO_NODE {
            if let Some(s) = symbol(system, nodes, c)? {
                let mut target = s;
                let nx = next(system, nodes, c)?;
                if nx != NO_NODE
                    && let Some(kw) = symbol(system, nodes, nx)?
                    && kw.is(b":as")
                {
                    let alias = next(system, nodes, nx)?;
                    if alias != NO_NODE
                        && let Some(a_sym) = symbol(system, nodes, alias)?
                    {
                        target = a_sym;
                        c = next(system, nodes, alias)?;
                    } else {
                        c = next(system, nodes, nx)?;
                    }
                } else {
                    c = nx;
                }
                let raw = target.get();
                let mut dot = raw.len();
                while dot > 0 && raw[dot - 1] != b'.' {
                    dot -= 1;
                }
                if Export::is_pascal_type(&raw[dot..]) {
                    let _ = self.add_tag(&target, b"struct");
                }
            } else {
                c = next(system, nodes, c)?;
            }
        }
        Ok(())
    }

    fn spelling_alias(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let t = child(system, nodes, 0, 2)?;
        let to = symbol(system, nodes, t)?;
        if name.is(b"char") {
            return match to {
                Some(s) if s.is(b"u8") || s.is(b"i8") => Ok(()),
                _ => Err(self.uncovered(&[b"a `char` alias other than u8 or i8"])),
            };
        }
        if self.cpp && crate::export::cpp::is_character_type(name.get()) {
            return Ok(());
        }
        let want: &[u8] = match name.get() {
            b"long" => b"i32",
            b"unsigned-long" => b"u32",
            b"long-long" => b"i64",
            b"unsigned-long-long" => b"u64",
            _ => b"",
        };
        let size = if want == b"i32" || want == b"u32" {
            4
        } else {
            8
        };
        match to {
            Some(s) if !want.is_empty() && s.is(want) && self.long == size => Ok(()),
            _ => Err(self.uncovered(&[b"top-level `deftype` other than a C++ integer alias"])),
        }
    }

    pub(super) fn string_of(&self, name: &Name) -> Option<Kept> {
        let mut i = 0;
        while i < self.kept_count {
            if self.kept[i].name == *name && self.kept[i].local.is_empty() {
                return Some(self.kept[i]);
            }
            i += 1;
        }
        None
    }
}

fn held() -> Name {
    match Name::from(b" held") {
        Some(n) => n,
        None => Name::new(),
    }
}

pub(super) fn name_at(system: &mut System, nodes: &mut Nodes, index: u32, n: u32) -> Result<Name, Fault> {
    let c = child(system, nodes, index, n)?;
    match symbol(system, nodes, c)? {
        Some(s) => Ok(s),
        None => Err(Fault::new(b"X005", b"export: a form without a name")),
    }
}

pub(super) fn parameter_number(
    system: &mut System,
    nodes: &mut Nodes,
    params: u32,
    name: &Name,
) -> Result<i64, Fault> {
    let mut stream = match FormStream::enter(system, nodes, params).map_err(lisp)? {
        Some(s) => s,
        None => return Ok(0),
    };
    let mut i = 1;
    while let Some(p) = stream.next_node(system, nodes).map_err(lisp)? {
        if let Some(n) = symbol(system, nodes, p)?
            && n == *name
        {
            return Ok(i);
        }
        let _ = stream.skip(system, nodes).map_err(lisp)?;
        let _ = stream.eat_map(system, nodes).map_err(lisp)?;
        i += 1;
    }
    Ok(0)
}

pub(super) fn text_of(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
    out: &mut [u8],
) -> Result<usize, Fault> {
    let n = get(system, nodes, index)?;
    let mut k = 0;
    while (k as u64) < n.length && k < out.len() {
        out[k] = match nodes.source_byte(system, n.start.offset + k as u64) {
            Ok(b) => b,
            Err(e) => return Err(lisp(e)),
        };
        k += 1;
    }
    Ok(k)
}

pub(super) fn word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}
