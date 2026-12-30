// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_infer::text::{Name, ShortName, Text};

use crate::typing::declarations::{Entry, Meaning};
use crate::typing::fault::Fault;
use crate::typing::source::{bytes, child, first, head, is_head, is_map, lookup, next, symbol};
use crate::typing::types::{I32, Kind, USIZE, VOID};

use super::Typing;
use super::emit::{cap_name, is_restrict};
use super::state::{ACCESSES, DECLARED_ACCESSES, JUMPS, Jump, Local};

const RANGE: i128 = 256;

impl Typing {
    pub fn closes(&mut self, system: &mut System, n: u32) -> Result<(), Fault> {
        let mut i = 0;
        while i < n {
            self.w(system, b")")?;
            i += 1;
        }
        Ok(())
    }

    pub fn defun(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let mut name = self.name_at(system, nodes, 0, 1)?;
        let is_spec = self.active_spec != u16::MAX;
        if is_spec {
            name = self.specs[self.active_spec as usize].spec_name;
        }
        if !is_spec && self.is_left_out(name.get()) {
            return Err(self.uncovered(&[
                b"a definition of `",
                name.get(),
                b"`, whose prototype in a header was left out because it is not covered",
            ]));
        }
        let mut part = child(system, nodes, 0, 2)?;
        let mut attrs = Text::new();
        let mut unprototyped = false;
        let mut is_static_always_inline = false;
        let mut is_extern_inline = false;
        let mut is_ctor = false;
        let mut is_dtor = false;
        self.access_count = 0;
        if is_map(system, nodes, part)? {
            unprototyped = lookup(system, nodes, part, b":unprototyped")? != NO_NODE;
            let is_static_fn = lookup(system, nodes, part, b":static")? != NO_NODE;
            is_extern_inline = !self.cpp
                && lookup(system, nodes, part, b":extern")? != NO_NODE
                && lookup(system, nodes, part, b":inline")? != NO_NODE;
            is_ctor = lookup(system, nodes, part, b":constructor")? != NO_NODE;
            is_dtor = lookup(system, nodes, part, b":destructor")? != NO_NODE;
            self.set_declaring(name.get());
            let r = self.attributes(system, nodes, part, b"function", &mut attrs);
            self.declaring_length = 0;
            r?;
            if is_extern_inline && !self.has_key(&attrs, b"private") {
                attrs.put(b", :private true");
            }
            is_static_always_inline = (is_static_fn || self.has_key(&attrs, b"private"))
                && (lookup(system, nodes, part, b":always_inline")? != NO_NODE
                    || super::emit::has_bytes(attrs.get(), b":inline :always"));
            let params = next(system, nodes, part)?;
            let mut at = first(system, nodes, part)?;
            while at != NO_NODE {
                let v = next(system, nodes, at)?;
                if let Some(k) = symbol(system, nodes, at)?
                    && k.is(b":access")
                {
                    let (r, size) = self.access(system, nodes, v, params)?;
                    self.add_access(system, nodes, params, r, size)?;
                }
                at = if v == NO_NODE {
                    NO_NODE
                } else {
                    next(system, nodes, v)?
                };
            }
            part = next(system, nodes, part)?;
        }
        if is_spec && !self.has_key(&attrs, b"private") {
            attrs.put(b", :private true");
        }
        {
            let result = next(system, nodes, part)?;
            let m = self.result_call_attributes(system, nodes, result)?;
            if m != NO_NODE {
                self.set_declaring(name.get());
                let r = self.attributes(system, nodes, m, b"function", &mut attrs);
                self.declaring_length = 0;
                r?;
            }
        }
        if !is_extern_inline {
            self.inherit_call_attributes(&name, &mut attrs);
        }
        if self.quiet
            && let Some((call, n)) = self.call_attributes(&attrs)
            && n > 0
            && super::emit::has_bytes(&call[..n], b":callback ")
        {
            self.note_callee(&name, &call[..n])?;
        }
        let params = part;
        let mut d = 0;
        while d < self.declared_access_count {
            let (f, r, size) = self.declared_access[d];
            if f == name {
                if parameter_name(system, nodes, params, r)?.is_none()
                    || size != 0 && parameter_name(system, nodes, params, size)?.is_none()
                {
                    return Err(self.uncovered(&[
                        b"an `access` attribute naming a parameter that is not there",
                    ]));
                }
                self.add_access(system, nodes, params, r, size)?;
            }
            d += 1;
        }
        let result = next(system, nodes, params)?;
        let mut ty = self.signature(system, nodes, params, result, unprototyped)?;
        if self.quiet {
            self.reach_use_type(ty);
        }
        if self.cpp_consts_of(&name, 0) == 0 && self.cpp_const_levels(system, nodes, result)? != 0 {
            self.cpp_note_consts(system, nodes, &name, params, result)?;
        }
        let deduced = super::emit::is_deduced(system, nodes, result)?;
        if self.quiet {
            self.decls.mark(system, &name, false)?;
        }
        self.decls.add(
            system,
            &Entry {
                name,
                cap: cap_name(&name),
                meaning: Meaning::Function,
                ty,
                value: 0,
            },
        )?;
        if self.quiet {
            if !self.cpp && (self.has_key(&attrs, b"private") || self.has_key(&attrs, b"inline")) {
                let body = next(system, nodes, result)?;
                if let Ok(Some(cv)) = self.const_return_body(system, nodes, body, 0) {
                    self.add_const_fn(name.get(), cv);
                }
            }
            if is_static_always_inline && !self.cpp {
                let body = next(system, nodes, result)?;
                if self.needs_inline_template(system, nodes, body, 0)? {
                    self.add_inline_template(name, self.form_pos);
                }
            }
            if deduced {
                let strings = self.strings;
                let saved_res = self.result;
                self.ahead = 1;
                self.deduce = true;
                self.result = VOID;
                let ok = self
                    .function_text(system, nodes, &name, &attrs, params, ty)
                    .is_ok();
                self.ahead = 0;
                self.deduce = false;
                self.strings = strings;
                let got = self.result;
                self.result = saved_res;
                if ok && got != VOID {
                    ty = self.types.with_result(ty, got)?;
                    self.reach_use_type(ty);
                    self.decls.add(
                        system,
                        &Entry {
                            name,
                            cap: cap_name(&name),
                            meaning: Meaning::Function,
                            ty,
                            value: 0,
                        },
                    )?;
                }
            }
            self.asm_label = Text::new();
            return Ok(());
        }
        if !is_spec && self.find_inline_template(&name).is_some() {
            self.w(system, b";; specialized on demand: (defn ")?;
            self.w(system, name.get())?;
            self.w(system, b" ..)\n")?;
            self.asm_label = Text::new();
            return Ok(());
        }
        if !is_spec && is_extern_inline {
            let ri = self.reach_index(name.get());
            if ri != super::state::NO_BODY && self.reach_real_defn[ri as usize] {
                self.asm_label = Text::new();
                return Ok(());
            }
        }
        let asm_label = self.asm_label;
        self.asm_label = Text::new();
        let f = self.types.get(ty);
        if f.variadic && !unprototyped {
            attrs.put(b", :variadic true");
        }
        if self.ahead != 0 {
            return self.function_text(system, nodes, &name, &attrs, params, ty);
        }
        let was_marked = self.decls.marked(system, &name, true)?;
        self.decls.mark(system, &name, true)?;
        let strings = self.strings;
        self.ahead = 1;
        self.deduce = deduced;
        let r = self.function_text(system, nodes, &name, &attrs, params, ty);
        self.ahead = 0;
        self.deduce = false;
        r?;
        if deduced {
            ty = self.types.with_result(ty, self.result)?;
            self.decls.add(
                system,
                &Entry {
                    name,
                    cap: cap_name(&name),
                    meaning: Meaning::Function,
                    ty,
                    value: 0,
                },
            )?;
            self.decls.mark(system, &name, true)?;
        }
        let body_node = next(system, nodes, result)?;
        if !was_marked
            && self.static_local_count > 0
            && self.node_mentions_symbol(system, nodes, body_node, &name, 0)?
        {
            self.declaration_now(system, &name, ty)?;
        }
        self.flush(system)?;
        self.strings = strings;
        self.ahead = 2;
        let r = self.function_text(system, nodes, &name, &attrs, params, ty);
        self.ahead = 0;
        r?;
        if asm_label.length > 0 && !is_extern_inline {
            let cap = cap_name(&name);
            self.w(system, b"(asm-global (.globl ")?;
            self.w(system, asm_label.get())?;
            self.w(system, b") (.set ")?;
            self.w(system, asm_label.get())?;
            self.w(system, b" ")?;
            self.w(system, cap.get())?;
            self.w(system, b"))\n")?;
        }
        if is_ctor {
            let cap = cap_name(&name);
            self.w(
                system,
                b"(def ^{:private true, :used true, :section \".init_array\"} __cap_ctor_",
            )?;
            self.w(system, cap.get())?;
            self.w(system, b" (fn [] unit) ")?;
            self.w(system, cap.get())?;
            self.w(system, b")\n")?;
        }
        if is_dtor {
            let cap = cap_name(&name);
            self.w(
                system,
                b"(def ^{:private true, :used true, :section \".fini_array\"} __cap_dtor_",
            )?;
            self.w(system, cap.get())?;
            self.w(system, b" (fn [] unit) ")?;
            self.w(system, cap.get())?;
            self.w(system, b")\n")?;
        }
        Ok(())
    }

    pub fn emit_cleanups(&mut self, system: &mut System, from_base: usize) -> Result<(), Fault> {
        let mut i = self.local_count;
        while i > from_base {
            i -= 1;
            self.emit_one_cleanup(system, i)?;
        }
        Ok(())
    }

    pub fn has_cleanups(&self, from_base: usize) -> bool {
        let mut i = self.local_count;
        while i > from_base {
            i -= 1;
            if !self.locals[i].cleanup.get().is_empty() {
                return true;
            }
        }
        false
    }

    pub fn has_label(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        if index == NO_NODE || head(system, nodes, index)?.is_none() {
            return Ok(false);
        }
        if is_head(system, nodes, index, b"label")? {
            return Ok(true);
        }
        let mut c = child(system, nodes, index, 1)?;
        while c != NO_NODE {
            if self.has_label(system, nodes, c)? {
                return Ok(true);
            }
            c = next(system, nodes, c)?;
        }
        Ok(false)
    }

    pub fn local_declaration(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        let attrs = child(system, nodes, index, 2)?;
        if is_map(system, nodes, attrs)? && lookup(system, nodes, attrs, b":extern")? != NO_NODE {
            self.extern_local(system, nodes, index, attrs)?;
            return Ok(false);
        }
        let (l, init, is_static) = self.local_type(system, nodes, index)?;
        if is_static {
            self.static_local(system, nodes, l, init, attrs)?;
            return Ok(false);
        }
        let is_vla = self.types.get(l.ty).kind == Kind::Vla;
        if self.flat && !self.is_reference(l.ty) && !is_vla {
            let mut h = self.hoisted[self.hoisted_next];
            self.hoisted_next += 1;
            h.ty = l.ty;
            h.consts = l.consts;
            h.cleanup = l.cleanup;
            h.scope_node = l.scope_node;
            h.decl_node = l.decl_node;
            self.bind(h)?;
            if init != NO_NODE {
                self.w(system, b"(set! ")?;
                self.w(system, h.cap.get())?;
                self.w(system, b" ")?;
                if l.entry_callee != u16::MAX {
                    self.w(system, b"(cast ")?;
                    self.spell(system, l.ty)?;
                    self.w(system, b" nil)")?;
                } else {
                    self.initializer(system, nodes, init, l.ty, false)?;
                }
                self.w(system, b")")?;
            }
            return Ok(false);
        }
        let flat = self.flat;
        self.flat = false;
        let mut written = attrs;
        if is_map(system, nodes, written)? {
            written = next(system, nodes, written)?;
        }
        if is_vla {
            if init != NO_NODE {
                return Err(self.uncovered(&[b"an initialized variable-length array"]));
            }
            let len_node = vla_length_node(system, nodes, written)?;
            if len_node == NO_NODE {
                return Err(self.uncovered(&[b"a variable-length array without a length"]));
            }
            let inner = self.types.get(l.ty).inner;
            let sym = symbol(system, nodes, len_node)?;
            let mut l = l;
            self.w(system, b"(let [")?;
            if let Some(s) = sym {
                l.ty = self.types.vla(inner, s.get())?;
                self.binding_meta(system, nodes, attrs)?;
                self.w(system, l.cap.get())?;
                self.w(system, b" (vla-alloc ")?;
                self.spell(system, l.ty)?;
                self.w(system, b" ")?;
                self.value(system, nodes, len_node, USIZE)?;
                self.w(system, b")]\n(defer (vla-restore ")?;
                self.w(system, l.cap.get())?;
                self.w(system, b"))")?;
            } else {
                let tmp = self.tag(b"vla", b"");
                l.ty = self.types.vla(inner, tmp.get())?;
                self.w(system, tmp.get())?;
                self.w(system, b" ")?;
                self.value(system, nodes, len_node, USIZE)?;
                self.w(system, b", ")?;
                self.binding_meta(system, nodes, attrs)?;
                self.w(system, l.cap.get())?;
                self.w(system, b" (vla-alloc ")?;
                self.spell(system, l.ty)?;
                self.w(system, b" ")?;
                self.w(system, tmp.get())?;
                self.w(system, b")]\n(defer (vla-restore ")?;
                self.w(system, l.cap.get())?;
                self.w(system, b"))")?;
            }
            self.bind(l)?;
            self.flat = flat;
            if flat {
                self.w(system, b"\n(tagbody")?;
            }
            return Ok(true);
        }
        let mut ref_tmp = ShortName::new();
        let mut ref_bw: &[u8] = b"";
        if init != NO_NODE && self.is_reference(l.ty) {
            let bw: &[u8] = if is_head(system, nodes, init, b"borrow")? {
                b"borrow"
            } else if is_head(system, nodes, init, b"borrow-mut")? {
                b"borrow-mut"
            } else {
                b""
            };
            if !bw.is_empty() {
                let inner = child(system, nodes, init, 1)?;
                if inner != NO_NODE && !self.cpp_is_place(system, nodes, inner)? {
                    ref_tmp = self.tag(b"__cap_ref", b"");
                    ref_bw = bw;
                    self.w(system, b"(let [^:mut ")?;
                    self.w(system, ref_tmp.get())?;
                    self.w(system, b" ")?;
                    let target_inner = self.types.unqualified(self.types.get(l.ty).inner)?;
                    let need_the = self.types.get(target_inner).kind == Kind::Pointer;
                    if need_the {
                        self.w(system, b"(the ")?;
                        self.spell(system, target_inner)?;
                        self.w(system, b" ")?;
                    }
                    if self.types.get(target_inner).kind == Kind::Array
                        && crate::typing::source::get(system, nodes, inner)?.kind
                            == cap_common::lisp::kind::Kind::Text
                    {
                        self.string(system, nodes, inner)?;
                    } else {
                        self.emit(system, nodes, inner)?;
                    }
                    if need_the {
                        self.w(system, b")")?;
                    }
                    self.w(system, b", ")?;
                }
            }
        }
        if ref_tmp.length == 0 {
            self.w(system, b"(let [")?;
        }
        self.binding_meta(system, nodes, attrs)?;
        self.w(system, l.cap.get())?;
        self.w(system, b" ")?;
        let own_name = name_of(system, nodes, index)?;
        let own = init != NO_NODE && names(system, nodes, init, &own_name)?;
        let k = self.types.get(l.ty).kind;
        let typed = (k != Kind::Int && k != Kind::Float && k != Kind::Bool)
            || init == NO_NODE
            || own
            || self.types.is_volatile(l.ty);
        if typed {
            self.w(system, b"(the ")?;
            self.spell_written(system, nodes, l.ty, written)?;
            self.w(system, b" ")?;
        }
        if ref_tmp.length > 0 {
            self.w(system, b"(")?;
            self.w(system, ref_bw)?;
            self.w(system, b" ")?;
            self.w(system, ref_tmp.get())?;
            self.w(system, b")")?;
        } else if init == NO_NODE || own {
            self.w(system, b"(uninit ")?;
            self.spell_written(system, nodes, l.ty, written)?;
            self.w(system, b")")?;
        } else if l.entry_callee != u16::MAX {
            self.w(system, b"nil")?;
        } else {
            let init_ty = self.types.unqualified(l.ty)?;
            self.initializer(system, nodes, init, init_ty, false)?;
        }
        if typed {
            self.w(system, b")")?;
        }
        self.w(system, b"]")?;
        self.bind(l)?;
        if own {
            self.w(system, b"\n(set! ")?;
            self.w(system, l.cap.get())?;
            self.w(system, b" ")?;
            self.initializer(system, nodes, init, l.ty, false)?;
            self.w(system, b")")?;
        }
        self.flat = flat;
        if flat {
            self.w(system, b"\n(tagbody")?;
        }
        Ok(true)
    }

    pub fn spell_written(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        t: u32,
        written: u32,
    ) -> Result<(), Fault> {
        let mut text = Text::new();
        self.written_text(system, nodes, t, written, &mut text)?;
        if text.full {
            return Err(Fault::new(b"R010", b"a type too long to write"));
        }
        self.w(system, text.get())
    }

    pub fn statement(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        self.deeper()?;
        let r = if self.flat {
            self.flat_statement(system, nodes, index)
        } else {
            self.statement_node(system, nodes, index)
        };
        self.depth -= 1;
        r
    }

    fn assigned(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        name: &Name,
    ) -> Result<bool, Fault> {
        if index == NO_NODE {
            return Ok(false);
        }
        let mut c = first(system, nodes, index)?;
        if c == NO_NODE {
            return Ok(false);
        }
        if let Some(h) = head(system, nodes, index)? {
            let a = child(system, nodes, index, 1)?;
            let target = match h.get() {
                b"set!" | b"pre-inc" | b"post-inc" | b"pre-dec" | b"post-dec" | b"addr-of"
                | b"borrow-mut" => a,
                b"set-op!" => next(system, nodes, a)?,
                _ => NO_NODE,
            };
            if target != NO_NODE
                && let Some(s) = symbol(system, nodes, target)?
                && s == *name
            {
                return Ok(true);
            }
            c = a;
        }
        while c != NO_NODE {
            if self.assigned(system, nodes, c, name)? {
                return Ok(true);
            }
            c = next(system, nodes, c)?;
        }
        Ok(false)
    }

    pub(crate) fn binding_meta(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        attrs: u32,
    ) -> Result<(), Fault> {
        let mut out = Text::new();
        let written = if is_map(system, nodes, attrs)? {
            next(system, nodes, attrs)?
        } else {
            attrs
        };
        let mask = self.cpp_const_levels(system, nodes, written)?;
        if mask != 0 {
            out.put(b", ");
            crate::typing::cpp::put_const_levels(&mut out, b":cpp/const", mask);
        }
        if is_restrict(system, nodes, written)? {
            out.put(b", :restrict true");
        }
        self.cpp_fn_consts(system, nodes, written, true, &mut out)?;
        if self.cpp && is_map(system, nodes, attrs)? {
            let mut k = first(system, nodes, attrs)?;
            while k != NO_NODE {
                let v = next(system, nodes, k)?;
                if let Some(key) = symbol(system, nodes, k)?
                    && key.get().starts_with(b":cpp/")
                {
                    out.put(b", ");
                    out.put(key.get());
                    out.put(b" ");
                    let mut b = [0u8; 256];
                    if let Some(s) = symbol(system, nodes, v)? {
                        out.put(s.get());
                    } else if v != NO_NODE
                        && crate::typing::source::get(system, nodes, v)?.kind
                            == cap_common::lisp::kind::Kind::Boolean
                    {
                        out.put(
                            if crate::typing::source::get(system, nodes, v)?.value != 0 {
                                b"true"
                            } else {
                                b"false"
                            },
                        );
                    } else if let Ok(Some(n)) = bytes(system, nodes, v, &mut b) {
                        out.string(&b[..n]);
                    } else {
                        return Err(self.uncovered(&[
                            b"`",
                            key.get(),
                            b"` on a local without a symbol, boolean or string",
                        ]));
                    }
                }
                k = next(system, nodes, v)?;
            }
        }
        if out.get().is_empty() {
            return self.w(system, b"^:mut ");
        }
        self.w(system, b"^{:mut true")?;
        self.w(system, out.get())?;
        self.w(system, b"} ")
    }

    fn body_ends_with_jump(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut c: u32,
    ) -> Result<bool, Fault> {
        let mut last = NO_NODE;
        while c != NO_NODE {
            if !is_head(system, nodes, c, b"loc")? {
                last = c;
            }
            c = next(system, nodes, c)?;
        }
        if last == NO_NODE {
            return Ok(false);
        }
        self.is_unconditional_break(system, nodes, last)
    }

    fn case_end(&mut self, system: &mut System, nodes: &mut Nodes, c: u32) -> Result<bool, Fault> {
        let mut n = next(system, nodes, c)?;
        while n != NO_NODE && is_head(system, nodes, n, b"loc")? {
            n = next(system, nodes, n)?;
        }
        Ok(n == NO_NODE
            || is_head(system, nodes, n, b"case")?
            || is_head(system, nodes, n, b"case-range")?
            || is_head(system, nodes, n, b"default")?)
    }

    fn case_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        v: u32,
        st: u32,
    ) -> Result<i128, Fault> {
        match self.constant_value(system, nodes, v)? {
            Some(x) => Ok(self.wrap(st, x)),
            None => Err(self.uncovered(&[b"a case label that is not constant"])),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn dispatch(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        st: u32,
        number: u32,
        k: &mut u32,
        default: &mut bool,
    ) -> Result<(), Fault> {
        if index == NO_NODE {
            return Ok(());
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(()),
        };
        match h.get() {
            b"switch" => return Ok(()),
            b"default" => *default = true,
            b"case" | b"case-range" => {
                *k += 1;
                let tag = self.switch_tag(number, b"c", *k);
                let lo = child(system, nodes, index, 1)?;
                let lv = self.case_value(system, nodes, lo, st)?;
                let hv = if h.is(b"case-range") {
                    let hi = child(system, nodes, index, 2)?;
                    self.case_value(system, nodes, hi, st)?
                } else {
                    lv
                };
                if hv < lv || hv - lv >= RANGE {
                    return Err(self.uncovered(&[b"a case range of more than 256 values"]));
                }
                let mut v = lv;
                while v <= hv {
                    self.w(system, b"\n(case ")?;
                    self.number(system, v)?;
                    self.w(system, b" (go ")?;
                    self.w(system, tag.get())?;
                    self.w(system, b"))")?;
                    v += 1;
                }
            }
            _ => {}
        }
        let mut c = child(system, nodes, index, 1)?;
        while c != NO_NODE {
            self.dispatch(system, nodes, c, st, number, k, default)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn dispatch_ifs(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        st: u32,
        number: u32,
        sw: &Name,
        k: &mut u32,
        default: &mut bool,
    ) -> Result<(), Fault> {
        if index == NO_NODE {
            return Ok(());
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(()),
        };
        match h.get() {
            b"switch" => return Ok(()),
            b"default" => *default = true,
            b"case" => {
                *k += 1;
                let tag = self.switch_tag(number, b"c", *k);
                let lo = child(system, nodes, index, 1)?;
                let lv = self.case_value(system, nodes, lo, st)?;
                self.w(system, b"\n(if (eq ")?;
                self.w(system, sw.get())?;
                self.w(system, b" (the ")?;
                self.spell_written(system, nodes, st, NO_NODE)?;
                self.w(system, b" ")?;
                self.number(system, lv)?;
                self.w(system, b")) (go ")?;
                self.w(system, tag.get())?;
                self.w(system, b"))")?;
            }
            b"case-range" => {
                *k += 1;
                let tag = self.switch_tag(number, b"c", *k);
                let lo = child(system, nodes, index, 1)?;
                let hi = child(system, nodes, index, 2)?;
                let lv = self.case_value(system, nodes, lo, st)?;
                let hv = self.case_value(system, nodes, hi, st)?;
                if hv >= lv {
                    self.w(system, b"\n(if (ge ")?;
                    self.w(system, sw.get())?;
                    self.w(system, b" (the ")?;
                    self.spell_written(system, nodes, st, NO_NODE)?;
                    self.w(system, b" ")?;
                    self.number(system, lv)?;
                    self.w(system, b")) (if (le ")?;
                    self.w(system, sw.get())?;
                    self.w(system, b" (the ")?;
                    self.spell_written(system, nodes, st, NO_NODE)?;
                    self.w(system, b" ")?;
                    self.number(system, hv)?;
                    self.w(system, b")) (go ")?;
                    self.w(system, tag.get())?;
                    self.w(system, b")))")?;
                }
            }
            _ => {}
        }
        let mut c = child(system, nodes, index, 1)?;
        while c != NO_NODE {
            self.dispatch_ifs(system, nodes, c, st, number, sw, k, default)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    fn emit_goto(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        label: &Name,
    ) -> Result<(), Fault> {
        let resolved = self.resolve_label(label);
        let mut to_run = [0usize; 64];
        let mut count = 0usize;
        let mut i = self.local_count;
        while i > 0 {
            i -= 1;
            if !self.locals[i].cleanup.get().is_empty() {
                let scope = self.locals[i].scope_node;
                let decl = self.locals[i].decl_node;
                let mut seen = decl == NO_NODE;
                let inside_after = scope != NO_NODE
                    && self
                        .label_after_decl_walk(system, nodes, scope, decl, label, &mut seen, 0)?;
                if !inside_after && count < to_run.len() {
                    to_run[count] = i;
                    count += 1;
                }
            }
        }
        if count == 0 {
            self.w(system, b"(go ")?;
            self.w(system, resolved.get())?;
            return self.w(system, b")");
        }
        self.w(system, b"(begin")?;
        let mut k = 0usize;
        while k < count {
            self.emit_one_cleanup(system, to_run[k])?;
            k += 1;
        }
        self.w(system, b"\n(go ")?;
        self.w(system, resolved.get())?;
        self.w(system, b"))")
    }

    fn emit_one_cleanup(&mut self, system: &mut System, idx: usize) -> Result<(), Fault> {
        let cl = self.locals[idx].cleanup;
        if cl.get().is_empty() {
            return Ok(());
        }
        let var = self.locals[idx].cap;
        let var_ptr_ty = self.types.pointer(self.locals[idx].ty)?;
        let fname = cl.name();
        let mut callee = cap_name(&fname);
        let mut param_ty = var_ptr_ty;
        if let Some(e) = self.decls.find(system, &fname)?
            && e.meaning == Meaning::Function
        {
            self.mention(system, &fname, e.ty)?;
            callee = self.callee_name(system, &fname)?;
            let fe = self.types.get(e.ty);
            if fe.count > 0 {
                param_ty = self.types.param(e.ty, 0);
            }
        }
        self.w(system, b"\n(")?;
        self.w(system, callee.get())?;
        if param_ty != var_ptr_ty {
            self.w(system, b" (cast ")?;
            self.spell(system, param_ty)?;
            self.w(system, b" (addr-of ")?;
            self.w(system, var.get())?;
            self.w(system, b")))")?;
        } else {
            self.w(system, b" (addr-of ")?;
            self.w(system, var.get())?;
            self.w(system, b"))")?;
        }
        Ok(())
    }

    fn ends(&mut self, system: &mut System, nodes: &mut Nodes, s: u32) -> Result<bool, Fault> {
        Ok(match head(system, nodes, s)? {
            Some(h) => match h.get() {
                b"return" | b"goto" | b"break" | b"continue" => true,
                _ => false,
            },
            None => false,
        })
    }

    fn extern_local(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        map: u32,
    ) -> Result<(), Fault> {
        let name = self.name_at(system, nodes, index, 1)?;
        let part = next(system, nodes, map)?;
        if next(system, nodes, part)? != NO_NODE {
            return Err(self.uncovered(&[b"a block-scope `extern` with an initializer"]));
        }
        let mut ty = self.ctype(system, nodes, part)?;
        if self.types.get(ty).kind == Kind::Function {
            let mut attrs = Text::new();
            self.set_declaring(name.get());
            let r = self.attributes(system, nodes, map, b"function", &mut attrs);
            self.declaring_length = 0;
            r?;
            if let Some((call, n)) = self.call_attributes(&attrs)
                && n > 0
            {
                self.note_callee(&name, &call[..n])?;
            }
            if self.decls.find(system, &name)?.is_none() {
                let mut t = Text::new();
                t.put(b"c/");
                t.put(name.get());
                let cap = match Name::from(t.get()) {
                    Some(n) => n,
                    None => return Err(Fault::new(b"R010", b"an extern's name is too long")),
                };
                self.decls.add(
                    system,
                    &Entry {
                        name,
                        cap,
                        meaning: Meaning::Function,
                        ty,
                        value: 0,
                    },
                )?;
            }
            return self.w(system, b"(begin)");
        }
        if !self.types.get(ty).complete {
            let ee = self.types.get(ty);
            if ee.kind == Kind::Array && self.types.get(ee.inner).complete {
                ty = self.types.array(ee.inner, 0)?;
            }
        }
        let mut attrs = Text::new();
        self.attributes(system, nodes, map, b"variable", &mut attrs)?;
        let mut t = Text::new();
        t.put(b"c/");
        t.put(name.get());
        let cap = match Name::from(t.get()) {
            Some(n) => n,
            None => return Err(Fault::new(b"R010", b"an extern's name is too long")),
        };
        self.deferred += 1;
        let r = self.foreign_def(system, cap, &attrs, ty);
        self.deferred -= 1;
        r?;
        self.w(system, b"(begin)")?;
        let short = self.short(&name)?;
        self.bind(Local {
            name: short,
            cap: self.short(&cap)?,
            ty,
            consts: 0,
            reg: ShortName::new(),
            const_value: None,
            const_sym: ShortName::new(),
            const_sym_off: 0,
            entry_callee: u16::MAX,
            cleanup: ShortName::new(),
            is_static: true,
            scope_node: self.current_scope,
            decl_node: index,
        })
    }

    fn flat_function(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        body: u32,
    ) -> Result<(), Fault> {
        let saved = self.local_count;
        self.hoist_children(system, nodes, body)?;
        self.local_count = saved;
        if self.hoisted_count > 0 {
            self.w(system, b"\n(let [")?;
            let mut i = 0;
            while i < self.hoisted_count {
                let h = self.hoisted[i];
                if i > 0 {
                    self.w(system, b", ")?;
                }
                self.binding_meta(system, nodes, self.hoisted_attrs[i])?;
                self.w(system, h.cap.get())?;
                self.w(system, b" (the ")?;
                self.spell(system, h.ty)?;
                self.w(system, b" (uninit ")?;
                self.spell(system, h.ty)?;
                self.w(system, b"))")?;
                i += 1;
            }
            self.w(system, b"]")?;
        }
        self.w(system, b"\n(tagbody\n")?;
        let c = child(system, nodes, body, 1)?;
        self.flat_items(system, nodes, c)?;
        self.w(system, b")")?;
        self.tail(system, nodes, body)?;
        if self.hoisted_count > 0 {
            self.w(system, b")")?;
        }
        Ok(())
    }

    fn flat_items(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut c: u32,
    ) -> Result<(), Fault> {
        let start = c;
        let saved = self.local_count;
        let saved_labels = self.local_label_count;
        let mut opened = 0;
        let mut first = true;
        while c != NO_NODE {
            if !first {
                self.w(system, b"\n")?;
            }
            first = false;
            let mut item = c;
            while is_head(system, nodes, item, b"label")? {
                let a = child(system, nodes, item, 1)?;
                let b = next(system, nodes, a)?;
                let l = match symbol(system, nodes, a)? {
                    Some(l) if is_head(system, nodes, b, b"local")? => l,
                    _ => break,
                };
                let resolved = self.resolve_label(&l);
                self.w(system, resolved.get())?;
                self.w(system, b"\n")?;
                item = b;
            }
            if is_head(system, nodes, item, b"local")? {
                if self.local_declaration(system, nodes, item)? {
                    opened += 1;
                }
            } else {
                self.statement(system, nodes, item)?;
            }
            c = next(system, nodes, c)?;
        }
        if !self.body_ends_with_jump(system, nodes, start)? {
            self.emit_cleanups(system, saved)?;
        }
        while opened > 0 {
            self.w(system, b"))")?;
            opened -= 1;
        }
        self.local_count = saved;
        self.local_label_count = saved_labels;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn flat_loop(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        init: u32,
        cond: u32,
        body: u32,
        step: u32,
        doing: bool,
    ) -> Result<(), Fault> {
        if init != NO_NODE && !is_head(system, nodes, init, b"begin")? {
            self.statement(system, nodes, init)?;
            self.w(system, b"\n")?;
        } else if init != NO_NODE {
            let mut c = child(system, nodes, init, 1)?;
            while c != NO_NODE {
                self.statement(system, nodes, c)?;
                self.w(system, b"\n")?;
                c = next(system, nodes, c)?;
            }
        }
        let top = self.tag(b"loop", b".top");
        let again = self.tag(b"loop", b".next");
        let end = self.tag(b"loop", b".end");
        let empty = cond == NO_NODE
            || is_head(system, nodes, cond, b"begin")? && child(system, nodes, cond, 1)? == NO_NODE;
        self.push(Jump {
            switch: false,
            exit: end,
            again,
            number: 0,
            cases: 0,
            local_base: self.local_count,
        })?;
        self.w(system, top.get())?;
        self.w(system, b"\n")?;
        if !doing && !empty {
            self.w(system, b"(if ")?;
            self.condition(system, nodes, cond)?;
            self.w(system, b" (begin) (go ")?;
            self.w(system, end.get())?;
            self.w(system, b"))\n")?;
        }
        self.substatement(system, nodes, body)?;
        self.w(system, b"\n")?;
        self.w(system, again.get())?;
        self.w(system, b"\n")?;
        if step != NO_NODE {
            self.effect(system, nodes, step)?;
            self.w(system, b"\n")?;
        }
        if doing && !empty {
            self.w(system, b"(if ")?;
            self.condition(system, nodes, cond)?;
            self.w(system, b" (go ")?;
            self.w(system, top.get())?;
            self.w(system, b"))\n")?;
        } else {
            self.w(system, b"(go ")?;
            self.w(system, top.get())?;
            self.w(system, b")\n")?;
        }
        self.jump_count -= 1;
        self.w(system, end.get())
    }

    pub(crate) fn flat_statement(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return self.effect(system, nodes, index),
        };
        let w = h.get();
        let control = match w {
            b"if" | b"while" | b"do-while" | b"for" | b"switch" | b"begin" | b"try" => true,
            _ => false,
        };
        if control && !self.has_targets(system, nodes, index)? {
            self.flat = false;
            let saved = self.local_count;
            let r = self.statement_node(system, nodes, index);
            self.local_count = saved;
            self.flat = true;
            return r;
        }
        let a = child(system, nodes, index, 1)?;
        let b = next(system, nodes, a)?;
        match h.get() {
            w if self.cpp && crate::typing::cpp::is_using(w) => self.raw(system, nodes, index),
            b"begin" => {
                let saved = self.local_count;
                let saved_labels = self.local_label_count;
                let saved_scope = self.current_scope;
                self.current_scope = index;
                self.flat_items(system, nodes, a)?;
                self.local_count = saved;
                self.local_label_count = saved_labels;
                self.current_scope = saved_scope;
                Ok(())
            }
            b"try" if self.cpp => self.cpp_try_typed(system, nodes, a),
            b"co-return" if self.cpp => {
                self.w(system, b"(co-return")?;
                if a != NO_NODE {
                    self.w(system, b" ")?;
                    self.emit(system, nodes, a)?;
                }
                self.w(system, b")")
            }
            b"local" => {
                if self.local_declaration(system, nodes, index)? {
                    self.w(system, b"))")?;
                }
                Ok(())
            }
            b"if" => {
                let c = next(system, nodes, b)?;
                if let Some(cv) = self.constant_value(system, nodes, a)? {
                    if cv != 0 && (c == NO_NODE || !self.has_targets(system, nodes, c)?) {
                        return self.substatement(system, nodes, b);
                    }
                    if cv == 0 && !self.has_targets(system, nodes, b)? {
                        return if c != NO_NODE {
                            self.substatement(system, nodes, c)
                        } else {
                            self.w(system, b"(begin)")
                        };
                    }
                }
                if let Some(known) = self.known_condition(system, nodes, a, 0)? {
                    if known && (c == NO_NODE || !self.has_targets(system, nodes, c)?) {
                        self.expression_statement(system, nodes, a)?;
                        self.w(system, b"\n")?;
                        return self.substatement(system, nodes, b);
                    }
                    if !known && !self.has_targets(system, nodes, b)? {
                        self.expression_statement(system, nodes, a)?;
                        if c != NO_NODE {
                            self.w(system, b"\n")?;
                            self.substatement(system, nodes, c)?;
                        }
                        return Ok(());
                    }
                }
                let end = self.tag(b"if", b".end");
                let other = if c != NO_NODE {
                    self.tag(b"if", b".else")
                } else {
                    end
                };
                self.w(system, b"(if ")?;
                self.condition(system, nodes, a)?;
                self.w(system, b" (begin) (go ")?;
                self.w(system, other.get())?;
                self.w(system, b"))\n")?;
                self.substatement(system, nodes, b)?;
                if c != NO_NODE {
                    self.w(system, b"\n(go ")?;
                    self.w(system, end.get())?;
                    self.w(system, b")\n")?;
                    self.w(system, other.get())?;
                    self.w(system, b"\n")?;
                    self.substatement(system, nodes, c)?;
                }
                self.w(system, b"\n")?;
                self.w(system, end.get())
            }
            b"while" => self.flat_loop(system, nodes, NO_NODE, a, b, NO_NODE, false),
            b"do-while" => self.flat_loop(system, nodes, NO_NODE, b, a, NO_NODE, true),
            b"for" => {
                let step = next(system, nodes, b)?;
                let body = next(system, nodes, step)?;
                let saved = self.local_count;
                let saved_scope = self.current_scope;
                self.current_scope = index;
                self.flat_loop(system, nodes, a, b, body, step, false)?;
                self.emit_cleanups(system, saved)?;
                self.local_count = saved;
                self.current_scope = saved_scope;
                Ok(())
            }
            b"switch" => self.flat_switch(system, nodes, a, b),
            b"case" | b"case-range" | b"default" => {
                let mut i = self.jump_count;
                let mut sw = NO_NODE;
                while i > 0 {
                    i -= 1;
                    if self.jumps[i].switch {
                        sw = i as u32;
                        break;
                    }
                }
                if sw == NO_NODE {
                    return Err(self.uncovered(&[b"a case label outside a switch"]));
                }
                let j = self.jumps[sw as usize];
                let tag = if h.is(b"default") {
                    self.switch_tag(j.number, b"default", 0)
                } else {
                    self.jumps[sw as usize].cases += 1;
                    self.switch_tag(j.number, b"c", j.cases + 1)
                };
                self.w(system, tag.get())?;
                self.w(system, b"\n")?;
                let s = if h.is(b"default") {
                    a
                } else {
                    self.labelled(system, nodes, index)?
                };
                self.statement(system, nodes, s)
            }
            b"label" => {
                let l = match symbol(system, nodes, a)? {
                    Some(l) => l,
                    None => return Err(self.uncovered(&[b"a label without a name"])),
                };
                let resolved = self.resolve_label(&l);
                self.w(system, resolved.get())?;
                if is_head(system, nodes, b, b"begin")? && child(system, nodes, b, 1)? == NO_NODE {
                    return Ok(());
                }
                self.w(system, b"\n")?;
                self.statement(system, nodes, b)
            }
            b"goto" => {
                let l = match symbol(system, nodes, a)? {
                    Some(l) => l,
                    None => return Err(self.uncovered(&[b"computed `goto`"])),
                };
                self.emit_goto(system, nodes, &l)
            }
            _ => self.statement_node(system, nodes, index),
        }
    }

    fn flat_switch(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        e: u32,
        body: u32,
    ) -> Result<(), Fault> {
        let st = self.type_of(system, nodes, e)?;
        if !self.types.is_integer(st) {
            return Err(self.uncovered(&[b"a switch on a value that is not an integer"]));
        }
        let st = self.promote(st);
        if self.try_const_switch(system, nodes, e, body, st)? {
            return Ok(());
        }
        self.counter += 1;
        let number = self.counter;
        let end = self.switch_tag(number, b"end", 0);
        let mut k = 0;
        let mut default = false;
        if self.has_large_range(system, nodes, body, st)? {
            let sw = self.switch_tag(number, b"v", 0);
            self.w(system, b"(let [")?;
            self.w(system, sw.get())?;
            self.w(system, b" ")?;
            self.value(system, nodes, e, st)?;
            self.w(system, b"] (begin")?;
            self.dispatch_ifs(system, nodes, body, st, number, &sw, &mut k, &mut default)?;
            self.w(system, b"\n(go ")?;
            let target = if default {
                self.switch_tag(number, b"default", 0)
            } else {
                end
            };
            self.w(system, target.get())?;
            self.w(system, b")))\n")?;
        } else {
            self.w(system, b"(switch ")?;
            self.value(system, nodes, e, st)?;
            self.dispatch(system, nodes, body, st, number, &mut k, &mut default)?;
            self.w(system, b"\n(default (go ")?;
            let target = if default {
                self.switch_tag(number, b"default", 0)
            } else {
                end
            };
            self.w(system, target.get())?;
            self.w(system, b")))\n")?;
        }
        self.push(Jump {
            switch: true,
            exit: self.short(&end)?,
            again: ShortName::new(),
            number,
            cases: 0,
            local_base: self.local_count,
        })?;
        self.substatement(system, nodes, body)?;
        self.jump_count -= 1;
        self.w(system, b"\n")?;
        self.w(system, end.get())
    }

    fn function_text(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        attrs: &Text,
        params: u32,
        ty: u32,
    ) -> Result<(), Fault> {
        let name = *name;
        let result = next(system, nodes, params)?;
        let body = next(system, nodes, result)?;
        let f = self.types.get(ty);
        self.function = name;
        self.body = body;
        self.result = f.inner;
        self.counter = 0;
        self.local_count = 0;
        self.jump_count = 0;
        self.hoisted_count = 0;
        self.hoisted_next = 0;
        self.static_local_count = 0;
        self.local_label_count = 0;
        let mut names = [Text::new(); 8];
        let mut named = 0;
        {
            let mut c = first(system, nodes, params)?;
            while c != NO_NODE && named < names.len() {
                if let Some(p) = symbol(system, nodes, c)? {
                    if p.is(b"...") {
                        break;
                    }
                    names[named].put(p.get());
                }
                named += 1;
                let t = next(system, nodes, c)?;
                c = next(system, nodes, t)?;
                if is_map(system, nodes, c)? {
                    c = next(system, nodes, c)?;
                }
            }
        }
        let mut attrs = *attrs;
        if !self.cpp && !self.in_header() {
            let mut zt = Text::new();
            let mut j = 0;
            while j < named {
                if crate::typing::contracts::library_zero_terminated(name.get(), j)
                    && !names[j].get().is_empty()
                {
                    if zt.length > 0 {
                        zt.put(b" ");
                    }
                    zt.put(names[j].get());
                }
                j += 1;
            }
            if zt.length > 0 {
                attrs.put(b", :zero-terminated [");
                attrs.put(zt.get());
                attrs.put(b"]");
            }
        }
        let attrs = &attrs;
        self.w(system, b"(defn ")?;
        let cap = cap_name(&name);
        self.w(system, cap.get())?;
        let mask = self.cpp_const_levels(system, nodes, result)?;
        if mask != 0 {
            let mut a = *attrs;
            a.put(b", ");
            crate::typing::cpp::put_const_levels(&mut a, b":cpp/result-const", mask);
            self.write_map(system, &a)?;
        } else {
            self.write_map(system, attrs)?;
        }
        self.w(system, b" [")?;
        let mut c = first(system, nodes, params)?;
        let mut i = 0;
        let mut rebind = [Local::new(); 64];
        let mut rebound = 0;
        while c != NO_NODE {
            let p = match symbol(system, nodes, c)? {
                Some(p) if p.is(b"...") => break,
                Some(p) => p,
                None => return Err(self.uncovered(&[b"a parameter without a name"])),
            };
            let t = next(system, nodes, c)?;
            let pt = self.types.param(ty, i);
            let p_short = self.short(&p)?;
            let p_cap = local_cap_name(p_short);
            if i > 0 {
                self.w(system, b", ")?;
            }
            self.w(system, p_cap.get())?;
            self.w(system, b" ")?;
            self.spell_written(system, nodes, pt, t)?;
            let mut pmap = Text::new();
            let mut a = 0;
            let bound = if !self.cpp && self.in_header() {
                crate::typing::contracts::defined_bound(name.get(), p.get())
            } else {
                None
            };
            let library = if !self.cpp && !self.in_header() && bound.is_none() {
                match crate::typing::contracts::library_bound(name.get(), i as usize) {
                    Some(j) if j < named && !names[j].get().is_empty() => Some(j),
                    _ => None,
                }
            } else {
                None
            };
            if let Some(n) = bound {
                pmap.put(b", :counted-by ");
                pmap.put(n);
                a = self.access_count;
            } else if let Some(j) = library {
                pmap.put(b", :counted-by ");
                pmap.put(names[j].get());
                a = self.access_count;
            }
            while a < self.access_count && !self.cpp {
                if self.access[a].0 == i + 1 {
                    pmap.put(b", :counted-by ");
                    if self.access[a].1.is_empty() {
                        pmap.put(b"1");
                    } else {
                        pmap.put(self.access[a].1.get());
                    }
                    break;
                }
                a += 1;
            }
            if is_restrict(system, nodes, t)? {
                pmap.put(b", :restrict true");
            }
            let opened = pmap.length > 0;
            if opened {
                self.w(system, b" {")?;
                self.w(system, &pmap.get()[2..])?;
            }
            if !self.cpp_parameter_attributes(system, nodes, t, opened)? && opened {
                self.w(system, b"}")?;
            }
            let p = p_short;
            let consts = self.type_const_levels(system, nodes, t)? as u8;
            let param_const = if self.active_spec != u16::MAX {
                let sp = &self.specs[self.active_spec as usize];
                if (i as usize) < (sp.arg_count as usize)
                    && (i as usize) < super::state::MAX_SPEC_ARGS
                    && sp.has_const[i as usize]
                {
                    Some(sp.const_vals[i as usize])
                } else {
                    None
                }
            } else {
                None
            };
            let (param_sym, param_sym_off) = if self.active_spec != u16::MAX {
                let sp = &self.specs[self.active_spec as usize];
                if (i as usize) < (sp.arg_count as usize)
                    && (i as usize) < super::state::MAX_SPEC_ARGS
                    && sp.has_sym[i as usize]
                {
                    (sp.const_syms[i as usize], sp.const_sym_offs[i as usize])
                } else {
                    (ShortName::new(), 0)
                }
            } else {
                (ShortName::new(), 0)
            };
            let l = Local {
                name: p,
                cap: p_cap,
                ty: pt,
                consts,
                reg: ShortName::new(),
                const_value: param_const,
                const_sym: param_sym,
                const_sym_off: param_sym_off,
                entry_callee: u16::MAX,
                cleanup: ShortName::new(),
                is_static: false,
                scope_node: body,
                decl_node: NO_NODE,
            };
            self.bind(l)?;
            let pe = self.types.get(pt);
            let wrapped = pe.atomic || (pe.volatile && self.types.is_volatile_leaf(pt));
            if !wrapped && self.assigned(system, nodes, body, &p.name())? {
                rebind[rebound] = l;
                rebound += 1;
            }
            c = next(system, nodes, t)?;
            if is_map(system, nodes, c)? {
                c = next(system, nodes, c)?;
            }
            i += 1;
        }
        self.w(system, b"] ")?;
        self.spell(system, f.inner)?;
        let mut k = 0;
        while k < rebound {
            self.w(system, b"\n(let [^:mut ")?;
            self.w(system, rebind[k].cap.get())?;
            self.w(system, b" ")?;
            self.w(system, rebind[k].cap.get())?;
            self.w(system, b"]")?;
            k += 1;
        }
        self.flat = self.needs_flat(system, nodes, body)?;
        self.function_flat = self.flat;
        let saved_scope = self.current_scope;
        self.current_scope = body;
        if self.flat {
            self.flat_function(system, nodes, body)?;
        } else {
            let saved = self.local_count;
            let items = child(system, nodes, body, 1)?;
            let opened = self.items(system, nodes, items)?;
            if !self.body_ends_with_jump(system, nodes, items)? {
                self.emit_cleanups(system, saved)?;
            }
            self.tail(system, nodes, body)?;
            self.closes(system, opened)?;
        }
        self.current_scope = saved_scope;
        k = 0;
        while k < rebound {
            self.w(system, b")")?;
            k += 1;
        }
        self.w(system, b")\n")
    }

    fn has_case(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        if index == NO_NODE {
            return Ok(false);
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(false),
        };
        match h.get() {
            b"case" | b"case-range" | b"default" => return Ok(true),
            b"switch" => return Ok(false),
            _ => {}
        }
        let mut c = child(system, nodes, index, 1)?;
        while c != NO_NODE {
            if self.has_case(system, nodes, c)? {
                return Ok(true);
            }
            c = next(system, nodes, c)?;
        }
        Ok(false)
    }

    fn has_jump(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        brk: bool,
    ) -> Result<bool, Fault> {
        if index == NO_NODE {
            return Ok(false);
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(false),
        };
        match h.get() {
            b"continue" if !brk => return Ok(true),
            b"break" if brk => return Ok(true),
            b"while" | b"do-while" | b"for" => return Ok(false),
            b"switch" if brk => return Ok(false),
            _ => {}
        }
        let mut c = child(system, nodes, index, 1)?;
        while c != NO_NODE {
            if self.has_jump(system, nodes, c, brk)? {
                return Ok(true);
            }
            c = next(system, nodes, c)?;
        }
        Ok(false)
    }

    fn has_large_range(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        st: u32,
    ) -> Result<bool, Fault> {
        if index == NO_NODE {
            return Ok(false);
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(false),
        };
        if h.is(b"switch") {
            return Ok(false);
        }
        if h.is(b"case-range") {
            let lo = child(system, nodes, index, 1)?;
            let hi = child(system, nodes, index, 2)?;
            let lv = self.case_value(system, nodes, lo, st)?;
            let hv = self.case_value(system, nodes, hi, st)?;
            if hv < lv || hv - lv >= RANGE {
                return Ok(true);
            }
        }
        let mut c = child(system, nodes, index, 1)?;
        while c != NO_NODE {
            if self.has_large_range(system, nodes, c, st)? {
                return Ok(true);
            }
            c = next(system, nodes, c)?;
        }
        Ok(false)
    }

    fn has_targets(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        if index == NO_NODE {
            return Ok(false);
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(false),
        };
        match h.get() {
            b"label" | b"case" | b"case-range" | b"default" => return Ok(true),
            b"switch" => {
                if !self.structured(system, nodes, index)? {
                    return Ok(true);
                }
                return self.has_label(system, nodes, index);
            }
            _ => {}
        }
        let mut c = child(system, nodes, index, 1)?;
        if h.is(b"if") || h.is(b"while") || h.is(b"switch") {
            c = next(system, nodes, c)?;
        } else if h.is(b"do-while") {
            return self.has_targets(system, nodes, c);
        } else if h.is(b"for") {
            let cond = next(system, nodes, c)?;
            let step = next(system, nodes, cond)?;
            let body = next(system, nodes, step)?;
            return self.has_targets(system, nodes, body);
        }
        while c != NO_NODE {
            if self.has_targets(system, nodes, c)? {
                return Ok(true);
            }
            c = next(system, nodes, c)?;
        }
        Ok(false)
    }

    pub(crate) fn hoist(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        if index == NO_NODE {
            return Ok(());
        }
        if is_head(system, nodes, index, b"local")? {
            let attrs = child(system, nodes, index, 2)?;
            if is_map(system, nodes, attrs)? && lookup(system, nodes, attrs, b":extern")? != NO_NODE
            {
                return Ok(());
            }
            let (l, _, is_static) = self.local_type(system, nodes, index)?;
            if is_static {
                return Ok(());
            }
            if self.is_reference(l.ty) || self.types.get(l.ty).kind == Kind::Vla {
                return self.bind(l);
            }
            if self.hoisted_count == 512 {
                return Err(Fault::new(b"R010", b"more than 512 locals in one function"));
            }
            let mut cap = l.cap;
            let mut k = 1;
            while self.taken(&cap) {
                k += 1;
                let mut t = Text::new();
                t.put(l.cap.get());
                t.put(b".");
                t.number(k);
                cap = match ShortName::from(t.get()) {
                    Some(n) => n,
                    None => return Err(Fault::new(b"R010", b"a local's name is too long")),
                };
            }
            let h = Local {
                name: l.name,
                cap,
                ty: l.ty,
                consts: l.consts,
                reg: l.reg,
                const_value: l.const_value,
                const_sym: l.const_sym,
                const_sym_off: l.const_sym_off,
                entry_callee: l.entry_callee,
                cleanup: l.cleanup,
                is_static: l.is_static,
                scope_node: l.scope_node,
                decl_node: l.decl_node,
            };
            self.hoisted[self.hoisted_count] = h;
            self.hoisted_attrs[self.hoisted_count] = child(system, nodes, index, 2)?;
            self.hoisted_count += 1;
            return self.bind(h);
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(()),
        };
        let control = match h.get() {
            b"if" | b"while" | b"do-while" | b"for" | b"switch" | b"begin" => true,
            _ => false,
        };
        if control && !self.has_targets(system, nodes, index)? {
            return Ok(());
        }
        let w = h.get();
        if w == b"record" || w == b"union" || w == b"enum" || w == b"deftype" {
            let quiet = self.quiet;
            self.quiet = true;
            let r = match w {
                b"deftype" => self.deftype(system, nodes, index),
                b"enum" => self.enumeration(system, nodes, index),
                _ => self.record(system, nodes, index, w == b"union"),
            };
            self.quiet = quiet;
            return r;
        }
        let statement = match h.get() {
            b"label" | b"case" | b"case-range" | b"default" => true,
            _ => control,
        };
        if !statement {
            return Ok(());
        }
        let mut c = child(system, nodes, index, 1)?;
        if h.is(b"if") || h.is(b"while") || h.is(b"switch") {
            c = next(system, nodes, c)?;
        } else if h.is(b"do-while") {
            self.hoist(system, nodes, c)?;
            return Ok(());
        } else if h.is(b"label") || h.is(b"case") {
            c = next(system, nodes, c)?;
        } else if h.is(b"case-range") {
            c = next(system, nodes, c)?;
            c = next(system, nodes, c)?;
        } else if h.is(b"for") {
            if c != NO_NODE && is_head(system, nodes, c, b"begin")? {
                let mut ic = child(system, nodes, c, 1)?;
                while ic != NO_NODE {
                    self.hoist(system, nodes, ic)?;
                    ic = next(system, nodes, ic)?;
                }
            } else if c != NO_NODE && is_head(system, nodes, c, b"local")? {
                self.hoist(system, nodes, c)?;
            }
            let cond = next(system, nodes, c)?;
            let step = next(system, nodes, cond)?;
            let body = next(system, nodes, step)?;
            self.hoist(system, nodes, body)?;
            return Ok(());
        }
        while c != NO_NODE {
            self.hoist(system, nodes, c)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    pub(crate) fn hoist_children(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        block: u32,
    ) -> Result<(), Fault> {
        let mut c = child(system, nodes, block, 1)?;
        while c != NO_NODE {
            self.hoist(system, nodes, c)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    pub(crate) fn is_reference(&self, t: u32) -> bool {
        let o = self.types.get(t).owner;
        o == crate::typing::cpp::READ || o == crate::typing::cpp::WRITE
    }

    fn is_unconditional_break(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        if index == NO_NODE {
            return Ok(false);
        }
        if is_head(system, nodes, index, b"break")?
            || is_head(system, nodes, index, b"return")?
            || is_head(system, nodes, index, b"continue")?
            || is_head(system, nodes, index, b"throw")?
            || is_head(system, nodes, index, b"rethrow")?
            || is_head(system, nodes, index, b"co-return")?
        {
            return Ok(true);
        }
        if is_head(system, nodes, index, b"begin")? {
            let mut c = child(system, nodes, index, 1)?;
            while c != NO_NODE {
                if is_head(system, nodes, c, b"loc")? {
                    c = next(system, nodes, c)?;
                    continue;
                }
                return self.is_unconditional_break(system, nodes, c);
            }
            return Ok(false);
        }
        if is_head(system, nodes, index, b"if")? {
            let a = child(system, nodes, index, 1)?;
            let b = next(system, nodes, a)?;
            let c = next(system, nodes, b)?;
            if let Some(known) = self.known_condition(system, nodes, a, 0)? {
                return if known {
                    self.is_unconditional_break(system, nodes, b)
                } else {
                    self.is_unconditional_break(system, nodes, c)
                };
            }
        }
        Ok(false)
    }

    fn items(&mut self, system: &mut System, nodes: &mut Nodes, mut c: u32) -> Result<u32, Fault> {
        let mut opened = 0;
        while c != NO_NODE {
            self.w(system, b"\n")?;
            if is_head(system, nodes, c, b"local")? {
                if self.local_declaration(system, nodes, c)? {
                    opened += 1;
                }
            } else {
                self.statement(system, nodes, c)?;
                if self.is_unconditional_break(system, nodes, c)? {
                    let mut rest = next(system, nodes, c)?;
                    let mut has_target = false;
                    while rest != NO_NODE {
                        if self.has_targets(system, nodes, rest)? {
                            has_target = true;
                            break;
                        }
                        rest = next(system, nodes, rest)?;
                    }
                    if !has_target {
                        break;
                    }
                }
            }
            c = next(system, nodes, c)?;
        }
        Ok(opened)
    }

    fn jump(&mut self, system: &mut System, brk: bool) -> Result<(), Fault> {
        let mut i = self.jump_count;
        while i > 0 {
            i -= 1;
            let j = self.jumps[i];
            if !brk && j.switch {
                continue;
            }
            let tag = if brk { j.exit } else { j.again };
            let need_cl = self.has_cleanups(j.local_base);
            if need_cl {
                self.w(system, b"(begin")?;
                self.emit_cleanups(system, j.local_base)?;
                self.w(system, b" ")?;
            }
            if tag.is_empty() {
                self.w(system, if brk { b"(break)" } else { b"(continue)" })?;
            } else {
                self.w(system, b"(go ")?;
                self.w(system, tag.get())?;
                self.w(system, b")")?;
            }
            if need_cl {
                self.w(system, b")")?;
            }
            return Ok(());
        }
        Err(self.uncovered(&[if brk {
            b"`break` outside a loop or switch"
        } else {
            b"`continue` outside a loop"
        }]))
    }

    fn label_after_decl_walk(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        decl: u32,
        target: &Name,
        seen: &mut bool,
        depth: u32,
    ) -> Result<bool, Fault> {
        if index == NO_NODE || depth > 128 {
            return Ok(false);
        }
        if index == decl {
            *seen = true;
            return Ok(false);
        }
        let n = crate::typing::source::get(system, nodes, index)?;
        if n.kind != cap_common::lisp::kind::Kind::List || n.first == NO_NODE {
            return Ok(false);
        }
        if let Some(h) = head(system, nodes, index)?
            && h.is(b"label")
        {
            let a = child(system, nodes, index, 1)?;
            if *seen
                && let Some(ln) = symbol(system, nodes, a)?
                && ln == *target
            {
                return Ok(true);
            }
            let b = next(system, nodes, a)?;
            return self.label_after_decl_walk(system, nodes, b, decl, target, seen, depth + 1);
        }
        let mut c = n.first;
        while c != NO_NODE {
            if self.label_after_decl_walk(system, nodes, c, decl, target, seen, depth + 1)? {
                return Ok(true);
            }
            c = next(system, nodes, c)?;
        }
        Ok(false)
    }

    fn labelled(&mut self, system: &mut System, nodes: &mut Nodes, s: u32) -> Result<u32, Fault> {
        if is_head(system, nodes, s, b"case-range")? {
            return child(system, nodes, s, 3);
        }
        child(system, nodes, s, 2)
    }

    fn large_case_range(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        s: u32,
    ) -> Result<bool, Fault> {
        let lo = child(system, nodes, s, 1)?;
        let hi = child(system, nodes, s, 2)?;
        let lv = match self.constant_value(system, nodes, lo)? {
            Some(v) => v,
            None => return Ok(true),
        };
        let hv = match self.constant_value(system, nodes, hi)? {
            Some(v) => v,
            None => return Ok(true),
        };
        Ok(hv < lv || hv - lv >= RANGE)
    }

    pub(crate) fn local_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(Local, u32, bool), Fault> {
        let name = self.name_at(system, nodes, index, 1)?;
        let mut part = child(system, nodes, index, 2)?;
        let mut is_static = false;
        let mut is_constexpr = false;
        let mut is_callback = false;
        let mut binding = false;
        let mut reg = ShortName::new();
        let mut cleanup = ShortName::new();
        let external =
            is_map(system, nodes, part)? && lookup(system, nodes, part, b":extern")? != NO_NODE;
        if external {
            part = next(system, nodes, part)?;
        } else if is_map(system, nodes, part)? {
            let mut k = first(system, nodes, part)?;
            while k != NO_NODE {
                let key = match symbol(system, nodes, k)? {
                    Some(s) => s,
                    None => Name::new(),
                };
                match key.get() {
                    b":static" => is_static = true,
                    b":register" | b":auto" | b":unused" | b":maybe_unused" | b":used"
                    | b":section" | b":aligned" | b":may_alias" | b":tls_model"
                    | b":__tls_model__" => {}
                    b":cheri_ccallback" | b":cheriot_ccallback" => is_callback = true,
                    b":asm" => {
                        let v = next(system, nodes, k)?;
                        let mut buf = [0u8; 64];
                        if let Some(n) = crate::typing::source::bytes(system, nodes, v, &mut buf)?
                            && let Some(s) = ShortName::from(&buf[..n])
                        {
                            reg = s;
                        }
                    }
                    b":cpp/binding" if self.cpp => binding = true,
                    b":cpp/constexpr" if self.cpp => is_constexpr = true,
                    k if self.cpp && k.starts_with(b":cpp/") => {}
                    b":cleanup" => {
                        let v = next(system, nodes, k)?;
                        if let Some(s) = symbol(system, nodes, v)? {
                            cleanup = self.short(&s)?;
                        } else {
                            return Err(self
                                .uncovered(&[b"the `cleanup` attribute without a function name"]));
                        }
                    }
                    b":_Thread_local" | b":thread_local" => {
                        return Err(self.uncovered(&[b"`_Thread_local`"]));
                    }
                    _ => {
                        let w = if key.length > 0 {
                            &key.get()[1..]
                        } else {
                            key.get()
                        };
                        return Err(self.uncovered(&[b"attribute `", w, b"` on a local"]));
                    }
                }
                k = next(system, nodes, k)?;
                k = next(system, nodes, k)?;
            }
            part = next(system, nodes, part)?;
        }
        let init = next(system, nodes, part)?;
        let ty = if is_auto_shape(system, nodes, part)? {
            if init == NO_NODE {
                return Err(self.uncovered(&[b"`__auto_type` without an initializer"]));
            }
            let t = self.type_of(system, nodes, init)?;
            if binding && self.types.get(t).kind == Kind::Array {
                t
            } else {
                self.decay(t)?
            }
        } else if init != NO_NODE
            && is_head(system, nodes, part, b"lease")?
            && super::emit::is_deduced(system, nodes, part)?
        {
            self.type_of(system, nodes, init)?
        } else {
            let t = self.ctype(system, nodes, part)?;
            self.sized(system, nodes, t, init)?
        };
        let mut ty = ty;
        if is_callback {
            ty = self.types.callback(ty)?;
        }
        if self.labels_only(system, nodes, init)?
            && let Some(l) = self.label_type(ty)?
        {
            ty = l;
            if is_static {
                let body = self.body;
                if self.written(system, nodes, body, &name)? {
                    return Err(self.uncovered(&[
                        b"a static label address that is written (kept between calls)",
                    ]));
                }
                is_static = false;
            }
        }
        let e = self.types.get(ty);
        if !e.complete || e.kind == Kind::Void {
            return Err(self.uncovered(&[b"local `", name.get(), b"` of incomplete type"]));
        }
        if e.kind == Kind::Function {
            return Err(self.uncovered(&[b"a function declared inside a function"]));
        }
        let raw_name = name;
        let name = self.short(&name)?;
        let consts = self.type_const_levels(system, nodes, part)? as u8;
        let const_value = if init != NO_NODE
            && reg.length == 0
            && self.types.is_integer(ty)
            && ((self.cpp || is_static) && (consts & 1) != 0
                || is_constexpr
                || (self.cpp
                    && self.body != NO_NODE
                    && !self.written(system, nodes, self.body, &raw_name)?))
        {
            self.constant_value(system, nodes, init)?
        } else {
            None
        };
        let mut entry_callee = u16::MAX;
        if reg.length > 0
            && init != NO_NODE
            && let Some(sym) = symbol(system, nodes, init)?
        {
            entry_callee = self.entry_callee_index(sym.get());
        }
        Ok((
            Local {
                name,
                cap: local_cap_name(name),
                ty,
                consts,
                reg,
                const_value,
                const_sym: ShortName::new(),
                const_sym_off: 0,
                entry_callee,
                cleanup,
                is_static,
                scope_node: self.current_scope,
                decl_node: index,
            },
            init,
            is_static,
        ))
    }

    fn needs_flat(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        if index == NO_NODE {
            return Ok(false);
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(false),
        };
        match h.get() {
            b"label" | b"goto" => return Ok(true),
            b"switch" if !self.structured(system, nodes, index)? => return Ok(true),
            _ => {}
        }
        let mut c = child(system, nodes, index, 1)?;
        while c != NO_NODE {
            if self.needs_flat(system, nodes, c)? {
                return Ok(true);
            }
            c = next(system, nodes, c)?;
        }
        Ok(false)
    }

    fn push(&mut self, j: Jump) -> Result<(), Fault> {
        if self.jump_count == JUMPS {
            return Err(Fault::new(
                b"R010",
                b"loops and switches nested deeper than 128",
            ));
        }
        self.jumps[self.jump_count] = j;
        self.jump_count += 1;
        Ok(())
    }

    fn statement_node(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return self.effect(system, nodes, index),
        };
        let a = child(system, nodes, index, 1)?;
        let b = next(system, nodes, a)?;
        match h.get() {
            b"loc" => {
                self.loc(system, nodes, index)?;
                self.raw(system, nodes, index)
            }
            w if self.cpp && crate::typing::cpp::is_using(w) => self.raw(system, nodes, index),
            b"declare" => {
                self.declare_at(system, nodes, index)?;
                self.w(system, b"(begin)")
            }
            b"local" => {
                if self.local_declaration(system, nodes, index)? {
                    self.w(system, b"(begin))")?;
                }
                Ok(())
            }
            b"begin" => {
                let saved = self.local_count;
                let saved_labels = self.local_label_count;
                let saved_scope = self.current_scope;
                self.current_scope = index;
                self.w(system, b"(begin")?;
                let opened = self.items(system, nodes, a)?;
                if !self.body_ends_with_jump(system, nodes, a)? {
                    self.emit_cleanups(system, saved)?;
                }
                self.closes(system, opened)?;
                self.local_count = saved;
                self.local_label_count = saved_labels;
                self.current_scope = saved_scope;
                self.w(system, b")")
            }
            b"try" if self.cpp => self.cpp_try_typed(system, nodes, a),
            b"co-return" if self.cpp => {
                self.w(system, b"(co-return")?;
                if a != NO_NODE {
                    self.w(system, b" ")?;
                    self.emit(system, nodes, a)?;
                }
                self.w(system, b")")
            }
            b"if" => {
                let c = next(system, nodes, b)?;
                if let Some(cv) = self.constant_value(system, nodes, a)? {
                    if cv != 0 && (c == NO_NODE || !self.has_targets(system, nodes, c)?) {
                        return self.substatement(system, nodes, b);
                    }
                    if cv == 0 && !self.has_targets(system, nodes, b)? {
                        return if c != NO_NODE {
                            self.substatement(system, nodes, c)
                        } else {
                            self.w(system, b"(begin)")
                        };
                    }
                }
                if let Some(known) = self.known_condition(system, nodes, a, 0)? {
                    if known && (c == NO_NODE || !self.has_targets(system, nodes, c)?) {
                        self.w(system, b"(begin ")?;
                        self.expression_statement(system, nodes, a)?;
                        self.w(system, b" ")?;
                        self.substatement(system, nodes, b)?;
                        return self.w(system, b")");
                    }
                    if !known && !self.has_targets(system, nodes, b)? {
                        self.w(system, b"(begin ")?;
                        self.expression_statement(system, nodes, a)?;
                        if c != NO_NODE {
                            self.w(system, b" ")?;
                            self.substatement(system, nodes, c)?;
                        }
                        return self.w(system, b")");
                    }
                }
                self.w(system, b"(if ")?;
                self.condition(system, nodes, a)?;
                self.w(system, b" ")?;
                self.substatement(system, nodes, b)?;
                if c != NO_NODE {
                    self.w(system, b" ")?;
                    self.substatement(system, nodes, c)?;
                }
                self.w(system, b")")
            }
            b"while" => self.while_loop(system, nodes, a, b, NO_NODE, NO_NODE),
            b"for" => {
                let cond = b;
                let step = next(system, nodes, cond)?;
                let body = next(system, nodes, step)?;
                let saved = self.local_count;
                let saved_scope = self.current_scope;
                self.current_scope = index;
                self.w(system, b"(begin")?;
                let opened = if is_head(system, nodes, a, b"begin")? {
                    let items = child(system, nodes, a, 1)?;
                    self.items(system, nodes, items)?
                } else {
                    self.w(system, b"\n")?;
                    self.statement(system, nodes, a)?;
                    0
                };
                self.w(system, b" ")?;
                self.while_loop(system, nodes, cond, body, step, NO_NODE)?;
                self.emit_cleanups(system, saved)?;
                self.closes(system, opened)?;
                self.local_count = saved;
                self.current_scope = saved_scope;
                self.w(system, b")")
            }
            b"do-while" => self.while_loop(system, nodes, b, a, NO_NODE, index),
            b"switch" => self.switch(system, nodes, a, b),
            b"break" | b"continue" => self.jump(system, h.is(b"break")),
            b"return" => {
                if a == NO_NODE {
                    if self.has_cleanups(0) {
                        self.w(system, b"(begin")?;
                        self.emit_cleanups(system, 0)?;
                        return self.w(system, b" (return))");
                    }
                    return self.w(system, b"(return)");
                }
                if self.deduce {
                    let t = self.type_of(system, nodes, a)?;
                    let e = self.types.get(t);
                    self.result = if e.kind == Kind::Array {
                        self.types.pointer(e.inner)?
                    } else {
                        t
                    };
                    self.deduce = false;
                }
                if self.result == VOID {
                    self.w(system, b"(begin ")?;
                    self.effect(system, nodes, a)?;
                    self.emit_cleanups(system, 0)?;
                    return self.w(system, b" (return))");
                }
                if self.has_cleanups(0) {
                    let rt = self.tag(b"ret", b"");
                    let r = self.result;
                    self.w(system, b"(let [")?;
                    self.w(system, rt.get())?;
                    self.w(system, b" (the ")?;
                    self.spell(system, r)?;
                    self.w(system, b" ")?;
                    self.value(system, nodes, a, r)?;
                    self.w(system, b")]")?;
                    self.emit_cleanups(system, 0)?;
                    self.w(system, b" (return ")?;
                    self.w(system, rt.get())?;
                    return self.w(system, b"))");
                }
                self.w(system, b"(return ")?;
                let r = self.result;
                self.value(system, nodes, a, r)?;
                self.w(system, b")")
            }
            b"static-assert" => {
                let e = child(system, nodes, index, 1)?;
                match self.constant_value(system, nodes, e)? {
                    Some(0) => Err(Fault::new(b"X006", b"static assertion failed")),
                    Some(_) => self.w(system, b"(begin)"),
                    None if self.cpp || self.in_header() => self.w(system, b"(begin)"),
                    None => {
                        Err(self
                            .uncovered(&[b"a `_Static_assert` whose condition is not constant"]))
                    }
                }
            }
            b"goto" if self.function_flat => {
                let l = match symbol(system, nodes, a)? {
                    Some(l) => l,
                    None => return Err(self.uncovered(&[b"computed `goto`"])),
                };
                self.emit_goto(system, nodes, &l)
            }
            b"record" | b"union" | b"enum" | b"deftype" => {
                self.deferred += 1;
                let r = match h.get() {
                    b"deftype" => self.deftype(system, nodes, index),
                    b"enum" => self.enumeration(system, nodes, index),
                    w => self.record(system, nodes, index, w == b"union"),
                };
                self.deferred -= 1;
                r?;
                self.w(system, b"(begin)")
            }
            b"asm" => self.asm(system, nodes, index),
            b"goto-indirect" => self.go_indirect(system, nodes, a),
            b"local-label" => self.local_label(system, nodes, index),
            b"case" | b"case-range" | b"default" => {
                Err(self.uncovered(&[b"a case label outside a switch"]))
            }
            _ => self.expression_statement(system, nodes, index),
        }
    }

    fn static_local(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        l: Local,
        init: u32,
        attrs: u32,
    ) -> Result<(), Fault> {
        let mut dup = 0usize;
        let mut si = 0usize;
        while si < self.static_local_count {
            if self.static_local_names[si] == l.name {
                dup += 1;
            }
            si += 1;
        }
        if self.static_local_count < 64 {
            self.static_local_names[self.static_local_count] = l.name;
            self.static_local_count += 1;
        }
        let mut t = Text::new();
        t.put(self.function.get());
        t.put(b".");
        t.put(l.name.get());
        if dup > 0 {
            t.put(b".");
            t.number((dup + 1) as i64);
        }
        if t.length > cap_infer::text::SHORT_NAME {
            self.counter += 1;
            t = Text::new();
            t.put(b"sl.");
            t.number(self.counter as i64);
            t.put(b".");
            t.put(l.name.get());
            if t.length > cap_infer::text::SHORT_NAME {
                t = Text::new();
                t.put(b"sl.");
                t.number(self.counter as i64);
            }
        }
        let cap = match Name::from(t.get()) {
            Some(n) => n,
            None => return Err(Fault::new(b"R010", b"a static local's name is too long")),
        };
        let mut map = Text::new();
        map.put(b"(def ^{:static true, :private true");
        if self.cpp && l.consts != 0 {
            map.put(b", ");
            crate::typing::cpp::put_const_levels(&mut map, b":cpp/const", l.consts as u32);
        }
        if is_map(system, nodes, attrs)? {
            self.attributes(system, nodes, attrs, b"variable", &mut map)?;
        }
        map.put(b"} ");
        self.deferred += 1;
        self.w(system, map.get())?;
        self.w(system, cap.get())?;
        self.w(system, b" ")?;
        self.spell(system, l.ty)?;
        self.w(system, b" ")?;
        let self_local = Local {
            name: l.name,
            cap: self.short(&cap)?,
            ty: l.ty,
            consts: l.consts,
            reg: ShortName::new(),
            const_value: l.const_value,
            const_sym: l.const_sym,
            const_sym_off: l.const_sym_off,
            entry_callee: u16::MAX,
            cleanup: ShortName::new(),
            is_static: true,
            scope_node: self.current_scope,
            decl_node: NO_NODE,
        };
        let saved_count = self.local_count;
        let saved_locals = self.locals;
        let mut sc = 0usize;
        let mut idx = 0usize;
        while idx < saved_count {
            if saved_locals[idx].is_static {
                self.locals[sc] = saved_locals[idx];
                sc += 1;
            }
            idx += 1;
        }
        if sc < self.locals.len() {
            self.locals[sc] = self_local;
            sc += 1;
        }
        self.local_count = sc;
        let r = if init == NO_NODE {
            self.zero(system, l.ty)
        } else {
            self.initializer(system, nodes, init, l.ty, true)
        };
        self.locals = saved_locals;
        self.local_count = saved_count;
        r?;
        self.w(system, b")\n")?;
        self.deferred -= 1;
        self.w(system, b"(begin)")?;
        self.bind(self_local)
    }

    fn structured(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        let body = child(system, nodes, index, 2)?;
        if !is_head(system, nodes, body, b"begin")? {
            return Ok(false);
        }
        let mut c = child(system, nodes, body, 1)?;
        let mut seen_case = false;
        let mut seen_default = false;
        while c != NO_NODE {
            let mut s = c;
            let mut labelled = false;
            loop {
                if is_head(system, nodes, s, b"case")? || is_head(system, nodes, s, b"case-range")?
                {
                    if seen_default {
                        return Ok(false);
                    }
                    if is_head(system, nodes, s, b"case-range")?
                        && self.large_case_range(system, nodes, s)?
                    {
                        return Ok(false);
                    }
                    labelled = true;
                    s = self.labelled(system, nodes, s)?;
                } else if is_head(system, nodes, s, b"default")? {
                    seen_default = true;
                    labelled = true;
                    s = child(system, nodes, s, 1)?;
                } else {
                    break;
                }
            }
            if labelled {
                seen_case = true;
            } else if !seen_case && !is_head(system, nodes, s, b"loc")? {
                return Ok(false);
            }
            if is_head(system, nodes, s, b"local")? {
                return Ok(false);
            }
            if self.has_case(system, nodes, s)? {
                return Ok(false);
            }
            c = next(system, nodes, c)?;
        }
        Ok(true)
    }

    pub(crate) fn substatement(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        let saved = self.local_count;
        let r = self.statement(system, nodes, index);
        self.local_count = saved;
        r
    }

    fn switch(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        e: u32,
        body: u32,
    ) -> Result<(), Fault> {
        let st = self.type_of(system, nodes, e)?;
        if !self.types.is_integer(st) {
            return Err(self.uncovered(&[b"a switch on a value that is not an integer"]));
        }
        let st = self.promote(st);
        if self.try_const_switch(system, nodes, e, body, st)? {
            return Ok(());
        }
        let mut excluded: Option<i128> = None;
        if self.active_spec != u16::MAX {
            let sp = self.specs[self.active_spec as usize];
            if sp.ne_param != u8::MAX && is_head(system, nodes, e, b"field")? {
                let base = child(system, nodes, e, 1)?;
                let fld_node = next(system, nodes, base)?;
                if let Some(fld) = symbol(system, nodes, fld_node)?
                    && fld.get() == sp.ne_field.get()
                {
                    let inner = if is_head(system, nodes, base, b"deref")? {
                        child(system, nodes, base, 1)?
                    } else {
                        base
                    };
                    if let Some(psym) = symbol(system, nodes, inner)?
                        && (sp.ne_param as usize) < self.local_count
                        && self.locals[sp.ne_param as usize].name.get() == psym.get()
                    {
                        excluded = Some(sp.ne_val);
                    }
                }
            }
        }
        let mut inner = false;
        let mut c = child(system, nodes, body, 1)?;
        while c != NO_NODE {
            let s = self.unlabel(system, nodes, c)?;
            let ends_case =
                is_head(system, nodes, s, b"break")? && self.case_end(system, nodes, c)?;
            if !ends_case && self.has_jump(system, nodes, s, true)? {
                inner = true;
            }
            c = next(system, nodes, c)?;
        }
        let exit = if inner {
            self.tag(b"end", b"")
        } else {
            ShortName::new()
        };
        self.push(Jump {
            switch: true,
            exit,
            again: ShortName::new(),
            number: 0,
            cases: 0,
            local_base: self.local_count,
        })?;
        if inner {
            self.w(system, b"(tagbody ")?;
        }
        self.w(system, b"(switch ")?;
        self.value(system, nodes, e, st)?;
        let mut c = child(system, nodes, body, 1)?;
        let mut open = false;
        let mut ended = true;
        let mut skip_case = false;
        while c != NO_NODE {
            let mut s = c;
            loop {
                let is_case = is_head(system, nodes, s, b"case")?;
                let is_range = is_head(system, nodes, s, b"case-range")?;
                let is_default = is_head(system, nodes, s, b"default")?;
                if !is_case && !is_range && !is_default {
                    break;
                }
                if open {
                    if !ended {
                        self.w(system, b" (fallthrough)")?;
                    }
                    self.w(system, b")")?;
                }
                skip_case = false;
                if is_default {
                    self.w(system, b"\n(default")?;
                    s = child(system, nodes, s, 1)?;
                    open = true;
                    ended = false;
                    continue;
                }
                let lo = child(system, nodes, s, 1)?;
                let lv = self.case_value(system, nodes, lo, st)?;
                let hv = if is_range {
                    let hi = child(system, nodes, s, 2)?;
                    self.case_value(system, nodes, hi, st)?
                } else {
                    lv
                };
                if hv < lv || hv - lv >= RANGE {
                    return Err(self.uncovered(&[b"a case range of more than 256 values"]));
                }
                if !is_range && excluded == Some(lv) {
                    s = self.labelled(system, nodes, s)?;
                    open = false;
                    ended = true;
                    skip_case = true;
                    continue;
                }
                let mut v = lv;
                while v < hv {
                    self.w(system, b"\n(case ")?;
                    self.number(system, v)?;
                    self.w(system, b" (fallthrough))")?;
                    v += 1;
                }
                self.w(system, b"\n(case ")?;
                self.number(system, hv)?;
                s = self.labelled(system, nodes, s)?;
                open = true;
                ended = false;
            }
            if open && !skip_case {
                if is_head(system, nodes, s, b"break")? && self.case_end(system, nodes, c)? {
                    ended = true;
                } else if is_head(system, nodes, s, b"loc")? {
                    self.w(system, b" ")?;
                    self.statement(system, nodes, s)?;
                } else {
                    self.w(system, b" ")?;
                    self.substatement(system, nodes, s)?;
                    ended = self.ends(system, nodes, s)?;
                }
            }
            c = next(system, nodes, c)?;
        }
        if open {
            self.w(system, b")")?;
        }
        self.w(system, b")")?;
        if inner {
            self.w(system, b" ")?;
            self.w(system, exit.get())?;
            self.w(system, b")")?;
        }
        self.jump_count -= 1;
        Ok(())
    }

    fn switch_tag(&self, number: u32, kind: &[u8], k: u32) -> Name {
        let mut t = Text::new();
        t.put(b"sw.");
        t.number(number as i64);
        t.put(b".");
        t.put(kind);
        if k > 0 {
            t.number(k as i64);
        }
        match Name::from(t.get()) {
            Some(n) => n,
            None => Name::new(),
        }
    }

    fn tail(&mut self, system: &mut System, nodes: &mut Nodes, body: u32) -> Result<(), Fault> {
        if self.result == VOID {
            return Ok(());
        }
        let mut last = NO_NODE;
        let mut c = child(system, nodes, body, 1)?;
        while c != NO_NODE {
            if !is_head(system, nodes, c, b"loc")? {
                last = c;
            }
            c = next(system, nodes, c)?;
        }
        if !self.flat
            && last != NO_NODE
            && (is_head(system, nodes, last, b"return")?
                || (self.cpp && is_head(system, nodes, last, b"co-return")?))
        {
            return Ok(());
        }
        if self.function.is(b"main") && self.result == I32 {
            return self.w(system, b"\n(return (the i32 0))");
        }
        self.w(system, b"\n(unreachable)")
    }

    fn taken(&self, cap: &ShortName) -> bool {
        let mut i = 0;
        while i < self.hoisted_count {
            if self.hoisted[i].cap == *cap {
                return true;
            }
            i += 1;
        }
        let mut i = 0;
        while i < self.local_count {
            if self.locals[i].cap == *cap {
                return true;
            }
            i += 1;
        }
        false
    }

    fn try_const_switch(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        e: u32,
        body: u32,
        st: u32,
    ) -> Result<bool, Fault> {
        let raw = match self.constant_value(system, nodes, e)? {
            Some(v) => v,
            None => return Ok(false),
        };
        if !is_head(system, nodes, body, b"begin")? || self.has_label(system, nodes, body)? {
            return Ok(false);
        }
        let target = self.wrap(st, raw);
        let mut match_c = NO_NODE;
        let mut match_s = NO_NODE;
        let mut def_c = NO_NODE;
        let mut def_s = NO_NODE;
        let mut c = child(system, nodes, body, 1)?;
        while c != NO_NODE {
            let mut s = c;
            loop {
                let is_case = is_head(system, nodes, s, b"case")?;
                let is_range = is_head(system, nodes, s, b"case-range")?;
                let is_default = is_head(system, nodes, s, b"default")?;
                if !is_case && !is_range && !is_default {
                    break;
                }
                if is_default {
                    let inner_s = child(system, nodes, s, 1)?;
                    def_c = c;
                    def_s = self.unlabel(system, nodes, inner_s)?;
                    s = inner_s;
                    continue;
                }
                let lo = child(system, nodes, s, 1)?;
                let lv = self.case_value(system, nodes, lo, st)?;
                let hv = if is_range {
                    let hi = child(system, nodes, s, 2)?;
                    self.case_value(system, nodes, hi, st)?
                } else {
                    lv
                };
                let inner_s = self.labelled(system, nodes, s)?;
                if target >= lv && target <= hv {
                    match_c = c;
                    match_s = self.unlabel(system, nodes, inner_s)?;
                }
                s = inner_s;
            }
            if is_head(system, nodes, s, b"local")? {
                return Ok(false);
            }
            if self.has_targets(system, nodes, s)? {
                return Ok(false);
            }
            c = next(system, nodes, c)?;
        }
        let (start_c, start_s) = if match_c != NO_NODE {
            (match_c, match_s)
        } else if def_c != NO_NODE {
            (def_c, def_s)
        } else {
            self.w(system, b"(begin)")?;
            return Ok(true);
        };
        let mut inner = false;
        let mut scan = start_c;
        while scan != NO_NODE {
            let s = if scan == start_c {
                start_s
            } else {
                self.unlabel(system, nodes, scan)?
            };
            if is_head(system, nodes, s, b"break")? {
                break;
            }
            if self.has_jump(system, nodes, s, true)? {
                inner = true;
            }
            scan = next(system, nodes, scan)?;
        }
        let exit = if inner {
            self.tag(b"end", b"")
        } else {
            ShortName::new()
        };
        if inner {
            self.push(Jump {
                switch: true,
                exit,
                again: ShortName::new(),
                number: 0,
                cases: 0,
                local_base: self.local_count,
            })?;
            self.w(system, b"(tagbody ")?;
        }
        self.w(system, b"(begin")?;
        let mut cur = start_c;
        while cur != NO_NODE {
            let s = if cur == start_c {
                start_s
            } else {
                self.unlabel(system, nodes, cur)?
            };
            if is_head(system, nodes, s, b"break")? {
                break;
            }
            if is_head(system, nodes, s, b"loc")? {
                self.w(system, b" ")?;
                self.statement(system, nodes, s)?;
            } else {
                self.w(system, b" ")?;
                self.substatement(system, nodes, s)?;
            }
            cur = next(system, nodes, cur)?;
        }
        self.w(system, b")")?;
        if inner {
            self.w(system, b" ")?;
            self.w(system, exit.get())?;
            self.w(system, b")")?;
            self.jump_count -= 1;
        }
        Ok(true)
    }

    fn unlabel(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut s: u32,
    ) -> Result<u32, Fault> {
        loop {
            if is_head(system, nodes, s, b"case")? || is_head(system, nodes, s, b"case-range")? {
                s = self.labelled(system, nodes, s)?;
            } else if is_head(system, nodes, s, b"default")? {
                s = child(system, nodes, s, 1)?;
            } else {
                return Ok(s);
            }
        }
    }

    fn while_loop(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        cond: u32,
        body: u32,
        step: u32,
        node: u32,
    ) -> Result<(), Fault> {
        let empty = cond == NO_NODE
            || is_head(system, nodes, cond, b"begin")? && child(system, nodes, cond, 1)? == NO_NODE;
        let forever = empty
            || match self.constant_value(system, nodes, cond)? {
                Some(v) => v != 0,
                None => false,
            };
        let doing = node != NO_NODE;
        let has_step = step != NO_NODE
            && !(is_head(system, nodes, step, b"begin")?
                && child(system, nodes, step, 1)? == NO_NODE);
        let wrap = (doing || has_step) && self.has_jump(system, nodes, body, false)?;
        let again = if wrap {
            self.tag(b"next", b"")
        } else {
            ShortName::new()
        };
        self.push(Jump {
            switch: false,
            exit: ShortName::new(),
            again,
            number: 0,
            cases: 0,
            local_base: self.local_count,
        })?;
        if doing || forever {
            self.w(system, b"(loop ")?;
        } else {
            self.w(system, b"(while ")?;
            self.condition(system, nodes, cond)?;
            self.w(system, b" ")?;
        }
        self.w(system, if wrap { b"(tagbody " } else { b"(begin " })?;
        self.substatement(system, nodes, body)?;
        if wrap {
            self.w(system, b" ")?;
            self.w(system, again.get())?;
        }
        self.w(system, b")")?;
        if has_step {
            let saved_ne = self.for_step_ne;
            if !doing && !forever && is_head(system, nodes, cond, b"ne")? {
                let lhs = child(system, nodes, cond, 1)?;
                let rhs = next(system, nodes, lhs)?;
                if is_head(system, nodes, lhs, b"field")?
                    && let Some(cv) = self.constant_value(system, nodes, rhs)?
                {
                    let obj = child(system, nodes, lhs, 1)?;
                    let fld = next(system, nodes, obj)?;
                    if let Some(vn) = symbol(system, nodes, obj)?
                        && let Some(fnm) = symbol(system, nodes, fld)?
                        && !self.node_mentions_symbol(system, nodes, body, &vn, 0)?
                        && let (Some(sv), Some(sf)) =
                            (ShortName::from(vn.get()), ShortName::from(fnm.get()))
                    {
                        self.for_step_ne = (sv, sf, cv);
                    }
                }
            }
            self.w(system, b" ")?;
            let sr = self.effect(system, nodes, step);
            self.for_step_ne = saved_ne;
            sr?;
        }
        if doing && !forever {
            self.w(system, b" (if ")?;
            self.condition(system, nodes, cond)?;
            self.w(system, b" (begin) (break))")?;
        }
        self.jump_count -= 1;
        self.w(system, b")")
    }

    fn written_text(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        t: u32,
        w: u32,
        out: &mut Text,
    ) -> Result<(), Fault> {
        if w != NO_NODE {
            if let Some(s) = symbol(system, nodes, w)?
                && self.find_spelled_record(system, s.get())? == Some(t)
                && !s.get().contains(&b'<')
                && !has_angle(&self.types, t)
            {
                out.put(s.get());
                return Ok(());
            }
            if is_head(system, nodes, w, b"const")? {
                let inner = child(system, nodes, w, 1)?;
                return self.written_text(system, nodes, t, inner, out);
            }
            let e = self.types.get(t);
            let plain = !e.volatile && !e.atomic && e.alias == 0;
            if plain
                && e.kind == Kind::Pointer
                && self.types.get(e.inner).kind != Kind::Function
                && self.types.get(e.inner).kind != Kind::Void
                && !(self.types.get(e.inner).kind == Kind::Array
                    && self.types.get(e.inner).length == crate::typing::types::NO_LENGTH)
                && is_head(system, nodes, w, b"ptr")?
            {
                let inner = child(system, nodes, w, 1)?;
                out.put(b"(ptr ");
                self.written_text(system, nodes, e.inner, inner, out)?;
                out.put(b")");
                return Ok(());
            }
            if plain
                && e.kind == Kind::Pointer
                && e.owner != 0
                && is_head(system, nodes, w, b"lease")?
            {
                let inner = child(system, nodes, w, 2)?;
                out.put(if e.owner == crate::typing::cpp::READ {
                    b"(lease read "
                } else {
                    b"(lease write "
                });
                self.written_text(system, nodes, e.inner, inner, out)?;
                out.put(b")");
                return Ok(());
            }
        }
        self.types.spell(t, out);
        Ok(())
    }
}

impl Typing {
    pub fn declared_accesses(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        attrs: u32,
        params: u32,
    ) -> Result<(), Fault> {
        let mut at = first(system, nodes, attrs)?;
        while at != NO_NODE {
            let v = next(system, nodes, at)?;
            if let Some(k) = symbol(system, nodes, at)?
                && k.is(b":access")
            {
                let (r, size) = self.access(system, nodes, v, params)?;
                let mut kept = false;
                let mut d = 0;
                while d < self.declared_access_count {
                    let (f, dr, _) = self.declared_access[d];
                    if f == *name && dr == r {
                        kept = true;
                    }
                    d += 1;
                }
                if !kept {
                    if self.declared_access_count == DECLARED_ACCESSES {
                        return Err(self.uncovered(&[
                            b"more `access` attributes on declarations than are kept",
                        ]));
                    }
                    self.declared_access[self.declared_access_count] = (*name, r, size);
                    self.declared_access_count += 1;
                }
            }
            at = if v == NO_NODE {
                NO_NODE
            } else {
                next(system, nodes, v)?
            };
        }
        Ok(())
    }

    fn access(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        v: u32,
        params: u32,
    ) -> Result<(u32, u32), Fault> {
        let mode = first(system, nodes, v)?;
        let r = if mode == NO_NODE {
            NO_NODE
        } else {
            next(system, nodes, mode)?
        };
        let size = if r == NO_NODE {
            NO_NODE
        } else {
            next(system, nodes, r)?
        };
        let reference = match self.constant_value(system, nodes, r)? {
            Some(k) if k >= 1 => k as u32,
            _ => return Err(self.uncovered(&[b"an `access` attribute without a parameter number"])),
        };
        let mut count = 0;
        if size != NO_NODE {
            let k = match self.constant_value(system, nodes, size)? {
                Some(k) if k >= 1 => k as u32,
                _ => {
                    return Err(self.uncovered(&[
                        b"an `access` attribute whose size is not a parameter number",
                    ]));
                }
            };
            if parameter_name(system, nodes, params, k)?.is_none() {
                return Err(self
                    .uncovered(&[b"an `access` attribute naming a parameter that is not there"]));
            }
            count = k;
        }
        if parameter_name(system, nodes, params, reference)?.is_none() {
            return Err(
                self.uncovered(&[b"an `access` attribute naming a parameter that is not there"])
            );
        }
        Ok((reference, count))
    }

    fn add_access(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        params: u32,
        reference: u32,
        size: u32,
    ) -> Result<(), Fault> {
        let mut a = 0;
        while a < self.access_count {
            if self.access[a].0 == reference {
                return Ok(());
            }
            a += 1;
        }
        if self.access_count == ACCESSES {
            return Err(self.uncovered(&[b"more `access` attributes on a function than are kept"]));
        }
        let count = if size == 0 {
            Name::new()
        } else {
            match parameter_name(system, nodes, params, size)? {
                Some(n) => n,
                None => Name::new(),
            }
        };
        self.access[self.access_count] = (reference, count);
        self.access_count += 1;
        Ok(())
    }
}

fn has_angle(types: &crate::typing::types::Types, t: u32) -> bool {
    let mut text = Text::new();
    types.spell(t, &mut text);
    text.get().contains(&b'<')
}

pub(crate) fn is_auto_shape(system: &mut System, nodes: &mut Nodes, t: u32) -> Result<bool, Fault> {
    let mut at = t;
    while at != NO_NODE {
        if is_head(system, nodes, at, b"const")? || is_head(system, nodes, at, b"ptr")? {
            at = child(system, nodes, at, 1)?;
            continue;
        }
        return Ok(match symbol(system, nodes, at)? {
            Some(s) => s.is(b"__auto_type"),
            None => false,
        });
    }
    Ok(false)
}

fn local_cap_name(name: ShortName) -> ShortName {
    if !cap_common::lisp::forms::is_head(name.get()) {
        return name;
    }
    let mut t = Text::new();
    t.put(b"c.");
    t.put(name.get());
    match ShortName::from(t.get()) {
        Some(n) => n,
        None => name,
    }
}

fn name_of(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Name, Fault> {
    let c = child(system, nodes, index, 1)?;
    match symbol(system, nodes, c)? {
        Some(n) => Ok(n),
        None => Ok(Name::new()),
    }
}

fn names(system: &mut System, nodes: &mut Nodes, index: u32, name: &Name) -> Result<bool, Fault> {
    if index == NO_NODE || name.is_empty() {
        return Ok(false);
    }
    if let Some(s) = symbol(system, nodes, index)? {
        return Ok(s == *name);
    }
    let mut c = first(system, nodes, index)?;
    while c != NO_NODE {
        if names(system, nodes, c, name)? {
            return Ok(true);
        }
        c = next(system, nodes, c)?;
    }
    Ok(false)
}

fn parameter_name(
    system: &mut System,
    nodes: &mut Nodes,
    params: u32,
    k: u32,
) -> Result<Option<Name>, Fault> {
    let mut p = first(system, nodes, params)?;
    let mut i = 1;
    while p != NO_NODE {
        let t = next(system, nodes, p)?;
        if i == k {
            return symbol(system, nodes, p);
        }
        let mut after = next(system, nodes, t)?;
        if is_map(system, nodes, after)? {
            after = next(system, nodes, after)?;
        }
        p = after;
        i += 1;
    }
    Ok(None)
}

fn vla_length_node(system: &mut System, nodes: &mut Nodes, mut t: u32) -> Result<u32, Fault> {
    let mut depth = 0;
    while t != NO_NODE && depth < 16 {
        let h = match head(system, nodes, t)? {
            Some(h) => h,
            None => return Ok(NO_NODE),
        };
        if h.is(b"array") || h.is(b"vla") {
            return child(system, nodes, t, 2);
        }
        if h.is(b"const")
            || h.is(b"volatile")
            || h.is(b"restrict")
            || h.is(b"sealed-cap")
            || h.is(b"atomic")
        {
            t = child(system, nodes, t, 1)?;
        } else if h.is(b"attributes") {
            t = child(system, nodes, t, 2)?;
        } else {
            return Ok(NO_NODE);
        }
        depth += 1;
    }
    Ok(NO_NODE)
}
