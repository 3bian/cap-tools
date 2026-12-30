// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::export::lower;
use cap_common::lisp::kind::Kind as Atom;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_infer::text::{Name, ShortName, Text};

use crate::typing::contracts;
use crate::typing::declarations::Meaning;
use crate::typing::fault::Fault;
use crate::typing::gnu;
use crate::typing::source::{
    bytes, child, first, get, head, is_head, is_vector, lookup, next, symbol,
};
use crate::typing::types::{
    BOOL, CF32, CF64, CF128, F32, F64, F128, I8, I32, ISIZE, Kind, LABEL, NO_LENGTH, U8, U16, U32,
    USIZE, VOID,
};

use super::Typing;
use super::emit::{cap_name, foreign_name};

pub const ATOMIC_PLACE: u8 = 3;
pub const LATER: usize = 16;

#[derive(Copy, Clone)]
struct NestedItem {
    dnode: u32,
    val: u32,
    path: [u32; 8],
    path_len: u8,
    path_pos: u8,
}

impl NestedItem {
    fn desig(dnode: u32, val: u32) -> NestedItem {
        NestedItem {
            dnode,
            val,
            path: [0; 8],
            path_len: 0,
            path_pos: 0,
        }
    }

    fn empty() -> NestedItem {
        NestedItem {
            dnode: NO_NODE,
            val: NO_NODE,
            path: [0; 8],
            path_len: 0,
            path_pos: 0,
        }
    }

    fn positional(path: [u32; 8], path_len: u8, val: u32) -> NestedItem {
        NestedItem {
            dnode: NO_NODE,
            val,
            path,
            path_len,
            path_pos: 0,
        }
    }

    fn step(self) -> NestedItem {
        NestedItem {
            dnode: NO_NODE,
            val: self.val,
            path: self.path,
            path_len: self.path_len,
            path_pos: self.path_pos + 1,
        }
    }
}

impl Typing {
    pub fn addressed(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        name: &Name,
    ) -> Result<bool, Fault> {
        if index == NO_NODE || head(system, nodes, index)?.is_none() {
            return Ok(false);
        }
        let a = child(system, nodes, index, 1)?;
        if is_head(system, nodes, index, b"addr-of")?
            && let Some(s) = symbol(system, nodes, a)?
            && s == *name
        {
            return Ok(true);
        }
        let mut c = a;
        while c != NO_NODE {
            if self.addressed(system, nodes, c, name)? {
                return Ok(true);
            }
            c = next(system, nodes, c)?;
        }
        Ok(false)
    }

    pub fn call(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        if let Some(n) = self.builtin_name(system, nodes, index)? {
            return self.builtin(system, nodes, &n, index);
        }
        let f = child(system, nodes, index, 1)?;
        let ft = self.callee(system, nodes, f)?;
        let direct = match self.direct(system, nodes, f)? {
            Some(s) => Some(self.unbuiltin(system, &s)?),
            None => None,
        };
        let e = self.types.get(ft);
        let mut hoisted_arg = [u32::MAX; 16];
        let mut hoisted_name = [ShortName::new(); 16];
        let mut hoisted_write = [false; 16];
        let mut hoisted_count = 0usize;
        if self.cpp {
            let mut scan = next(system, nodes, f)?;
            let mut si = 0u32;
            while scan != NO_NODE && hoisted_count < 16 {
                if si < e.count {
                    let pt = self.types.param(ft, si);
                    let pt_e = self.types.get(pt);
                    if pt_e.kind == Kind::Pointer
                        && (pt_e.owner == crate::typing::cpp::READ
                            || pt_e.owner == crate::typing::cpp::WRITE)
                    {
                        let is_read_form = pt_e.owner == crate::typing::cpp::READ
                            && is_head(system, nodes, scan, b"borrow")?;
                        let is_write_form = pt_e.owner == crate::typing::cpp::WRITE
                            && is_head(system, nodes, scan, b"borrow-mut")?;
                        let mut val_node = NO_NODE;
                        if is_read_form || is_write_form {
                            let mut a = child(system, nodes, scan, 1)?;
                            while is_head(system, nodes, a, b"comma")?
                                || is_head(system, nodes, a, b"begin")?
                            {
                                let mut last = NO_NODE;
                                let mut all_pure = true;
                                let mut c = child(system, nodes, a, 1)?;
                                while c != NO_NODE {
                                    let nx = next(system, nodes, c)?;
                                    if nx == NO_NODE {
                                        last = c;
                                    } else if !self.pure(system, nodes, c)? {
                                        all_pure = false;
                                        break;
                                    }
                                    c = nx;
                                }
                                if all_pure && last != NO_NODE {
                                    a = last;
                                } else {
                                    break;
                                }
                            }
                            if a != NO_NODE
                                && !self.cpp_is_place(system, nodes, a)?
                                && !is_head(system, nodes, a, b"set!")?
                            {
                                let at = self.type_of(system, nodes, a)?;
                                let ae = self.types.get(at);
                                let already_lease = ae.kind == Kind::Pointer
                                    && (ae.owner == crate::typing::cpp::READ
                                        || ae.owner == crate::typing::cpp::WRITE);
                                let already_ptr_to_inner = ae.kind == Kind::Pointer
                                    && ae.owner == crate::typing::cpp::POINTER
                                    && self.types.plain(ae.inner) == self.types.plain(pt_e.inner);
                                let mut if_places = false;
                                if is_head(system, nodes, a, b"if")? {
                                    let cond = child(system, nodes, a, 1)?;
                                    let then = next(system, nodes, cond)?;
                                    let els = next(system, nodes, then)?;
                                    if els != NO_NODE
                                        && self.cpp_is_place(system, nodes, then)?
                                        && self.cpp_is_place(system, nodes, els)?
                                    {
                                        if_places = true;
                                    }
                                }
                                if !already_lease && !already_ptr_to_inner && !if_places {
                                    val_node = a;
                                }
                            }
                        } else {
                            let from = self.type_of(system, nodes, scan)?;
                            let from_d = self.decay(from)?;
                            let from_e = self.types.get(from_d);
                            let inner_e = self.types.get(pt_e.inner);
                            let same_int_layout = from_e.kind == Kind::Int
                                && inner_e.kind == Kind::Int
                                && from_e.size == inner_e.size
                                && from_e.signed == inner_e.signed
                                && from_e.intcap == inner_e.intcap;
                            let is_int_const = self.types.is_integer(from)
                                && !self.is_layout(system, nodes, scan)?
                                && self.constant_value(system, nodes, scan)?.is_some();
                            let direct_match = self.types.plain(from_d)
                                == self.types.plain(pt_e.inner)
                                || same_int_layout;
                            if is_int_const || direct_match {
                                let mut begin_place = false;
                                if is_head(system, nodes, scan, b"begin")? {
                                    let mut last = NO_NODE;
                                    let mut c = child(system, nodes, scan, 1)?;
                                    while c != NO_NODE {
                                        last = c;
                                        c = next(system, nodes, c)?;
                                    }
                                    if last != NO_NODE
                                        && (self.cpp_is_place(system, nodes, last)?
                                            || is_head(system, nodes, last, b"set!")?)
                                    {
                                        begin_place = true;
                                    }
                                }
                                if !self.cpp_is_place(system, nodes, scan)?
                                    && !is_head(system, nodes, scan, b"set!")?
                                    && !begin_place
                                {
                                    val_node = scan;
                                }
                            }
                        }
                        if val_node != NO_NODE {
                            let tmp = self.tag(b"__cap_ref", b"");
                            let inner_ty = self.types.unqualified(pt_e.inner)?;
                            let need_the = self.types.get(inner_ty).kind == Kind::Pointer;
                            self.w(system, b"(let [^:mut ")?;
                            self.w(system, tmp.get())?;
                            self.w(system, b" ")?;
                            if need_the {
                                self.w(system, b"(the ")?;
                                self.spell(system, inner_ty)?;
                                self.w(system, b" ")?;
                            }
                            self.value(system, nodes, val_node, pt_e.inner)?;
                            if need_the {
                                self.w(system, b")")?;
                            }
                            self.w(system, b"] ")?;
                            hoisted_arg[hoisted_count] = si;
                            hoisted_name[hoisted_count] = tmp;
                            hoisted_write[hoisted_count] = pt_e.owner == crate::typing::cpp::WRITE;
                            hoisted_count += 1;
                        }
                    }
                }
                scan = next(system, nodes, scan)?;
                si += 1;
            }
        }
        self.w(system, b"(")?;
        match direct {
            Some(name) => {
                if let Some(tmpl) = self.find_inline_template(&name) {
                    let mut has_const = [false; super::state::MAX_SPEC_ARGS];
                    let mut const_vals = [0i128; super::state::MAX_SPEC_ARGS];
                    let mut has_sym = [false; super::state::MAX_SPEC_ARGS];
                    let mut const_syms = [ShortName::new(); super::state::MAX_SPEC_ARGS];
                    let mut const_sym_offs = [0i128; super::state::MAX_SPEC_ARGS];
                    let mut ac = 0usize;
                    let mut any_const = false;
                    let mut a_scan = next(system, nodes, f)?;
                    let mut ne_param: u8 = u8::MAX;
                    let mut ne_field = ShortName::new();
                    let mut ne_val: i128 = 0;
                    while a_scan != NO_NODE && ac < super::state::MAX_SPEC_ARGS {
                        if let Some(cv) = self.constant_value(system, nodes, a_scan)? {
                            has_const[ac] = true;
                            const_vals[ac] = cv;
                            any_const = true;
                        } else if !self.for_step_ne.0.is_empty()
                            && is_head(system, nodes, a_scan, b"addr-of")?
                        {
                            let inner_arg = child(system, nodes, a_scan, 1)?;
                            if let Some(av) = symbol(system, nodes, inner_arg)?
                                && av.get() == self.for_step_ne.0.get()
                            {
                                ne_param = ac as u8;
                                ne_field = self.for_step_ne.1;
                                ne_val = self.for_step_ne.2;
                                any_const = true;
                            }
                        }
                        if !has_const[ac]
                            && let Some((sym, off)) =
                                self.symbolic_address_offset(system, nodes, a_scan)?
                        {
                            has_sym[ac] = true;
                            const_syms[ac] = sym;
                            const_sym_offs[ac] = off;
                            any_const = true;
                        }
                        ac += 1;
                        a_scan = next(system, nodes, a_scan)?;
                    }
                    let _ = any_const;
                    if !self.quiet
                        && let Some(spec_idx) = self.get_or_add_spec(
                            tmpl,
                            &name,
                            ac as u8,
                            &has_const,
                            &const_vals,
                            &has_sym,
                            &const_syms,
                            &const_sym_offs,
                            ne_param,
                            ne_field,
                            ne_val,
                        )
                    {
                        let spec_name = self.specs[spec_idx].spec_name;
                        if !self.quiet && self.ahead != 2 && !self.specs[spec_idx].declared {
                            self.specs[spec_idx].declared = true;
                            self.declaration(system, &spec_name, ft)?;
                        }
                        self.w(system, spec_name.get())?;
                    } else {
                        let cap = self.callee_name(system, &name)?;
                        self.w(system, cap.get())?;
                    }
                } else {
                    let cap = self.callee_name(system, &name)?;
                    self.w(system, cap.get())?;
                }
            }
            None => self.emit(system, nodes, f)?,
        }
        let mut arg = next(system, nodes, f)?;
        let mut i = 0;
        while arg != NO_NODE {
            let pt = if i < e.count {
                self.types.param(ft, i)
            } else if e.variadic {
                let t = self.type_of(system, nodes, arg)?;
                let t = self.decay(t)?;
                let k = self.types.get(t);
                if k.kind == Kind::Float && k.size < 8 {
                    F64
                } else if self.types.is_integer(t) || k.kind == Kind::Bool {
                    self.promote(t)
                } else {
                    t
                }
            } else {
                return Err(self.uncovered(&[b"a call with too many arguments"]));
            };
            self.w(system, b" ")?;
            let mut hi = 0usize;
            let mut found_hoisted = usize::MAX;
            while hi < hoisted_count {
                if hoisted_arg[hi] == i {
                    found_hoisted = hi;
                    break;
                }
                hi += 1;
            }
            if found_hoisted != usize::MAX {
                self.w(
                    system,
                    if hoisted_write[found_hoisted] {
                        b"(borrow-mut "
                    } else {
                        b"(borrow "
                    },
                )?;
                self.w(system, hoisted_name[found_hoisted].get())?;
                self.w(system, b")")?;
            } else {
                self.value(system, nodes, arg, pt)?;
            }
            arg = next(system, nodes, arg)?;
            i += 1;
        }
        if i < e.count {
            return Err(self.uncovered(&[b"a call with too few arguments"]));
        }
        self.w(system, b")")?;
        let mut hc = 0usize;
        while hc < hoisted_count {
            self.w(system, b")")?;
            hc += 1;
        }
        if let Some(name) = direct {
            self.mention(system, &name, ft)?;
        }
        Ok(())
    }

    pub fn callee(&mut self, system: &mut System, nodes: &mut Nodes, f: u32) -> Result<u32, Fault> {
        let s = match self.direct(system, nodes, f)? {
            Some(s) => s,
            None => {
                let t = self.type_of(system, nodes, f)?;
                let e = self.types.get(t);
                if e.kind == Kind::Function {
                    return Ok(t);
                }
                if e.kind == Kind::Pointer && self.types.get(e.inner).kind == Kind::Function {
                    return Ok(e.inner);
                }
                return Err(self.uncovered(&[b"a call of a value that is not a function"]));
            }
        };
        if let Some(what) = unsupported_call(s.get()) {
            return Err(self.uncovered(&[what]));
        }
        let orig = s;
        let s = self.unbuiltin(system, &s)?;
        match self.decls.find(system, &s)? {
            Some(e) if e.meaning == Meaning::Function => Ok(e.ty),
            Some(_) => {
                Err(self.uncovered(&[b"a call of `", s.get(), b"`, which is not a function"]))
            }
            None => {
                if let Some(lib) = gnu::library(orig.get()) {
                    let pv = self.types.pointer(VOID)?;
                    let ch = if self.types.target.char_signed { I8 } else { U8 };
                    let pc = self.types.pointer(ch)?;
                    let ft = match lib {
                        b"memcpy" | b"mempcpy" | b"memmove" => {
                            self.types.function(pv, &[pv, pv, USIZE], false)?
                        }
                        b"memset" | b"memchr" => {
                            self.types.function(pv, &[pv, I32, USIZE], false)?
                        }
                        b"rawmemchr" => self.types.function(pv, &[pv, I32], false)?,
                        b"bzero" => self.types.function(VOID, &[pv, USIZE], false)?,
                        b"memcmp" | b"strncmp" => {
                            self.types.function(I32, &[pv, pv, USIZE], false)?
                        }
                        b"strcpy" | b"stpcpy" | b"strcat" => {
                            self.types.function(pc, &[pc, pc], false)?
                        }
                        b"strncpy" | b"stpncpy" | b"strncat" => {
                            self.types.function(pc, &[pc, pc, USIZE], false)?
                        }
                        b"strcmp" => self.types.function(I32, &[pc, pc], false)?,
                        b"strchr" | b"strrchr" => self.types.function(pc, &[pc, I32], false)?,
                        b"strlen" => self.types.function(USIZE, &[pc], false)?,
                        b"strnlen" => self.types.function(USIZE, &[pc, USIZE], false)?,
                        b"abort" => self.types.function(VOID, &[], false)?,
                        _ => self.types.function(pv, &[pv], true)?,
                    };
                    return Ok(ft);
                }
                let w = s.get();
                if w.len() > 10 && &w[..10] == b"__builtin_" {
                    return Err(self.uncovered(&[b"`", w, b"`"]));
                }
                Err(self.uncovered(&[
                    b"a call of `",
                    w,
                    b"`, which is not declared (implicit declaration)",
                ]))
            }
        }
    }

    pub fn callee_name(&mut self, system: &mut System, name: &Name) -> Result<Name, Fault> {
        if self.decls.marked(system, name, false)? {
            Ok(cap_name(name))
        } else if let Some(e) = self.decls.find(system, name)?
            && e.meaning == Meaning::Function
            && e.cap.get().starts_with(b"c/")
        {
            Ok(e.cap)
        } else {
            Ok(foreign_name(name))
        }
    }

    pub fn close(&mut self, system: &mut System, from: u32, to: u32) -> Result<(), Fault> {
        if self.unconverted(from, to) {
            return Ok(());
        }
        let f = self.types.get(from);
        let t = self.types.get(to);
        if self.cpp_close(system, from, &f, &t, to)? {
            return Ok(());
        }
        if t.kind == Kind::Void {
            return self.w(system, b")");
        }
        if t.kind == Kind::Bool {
            self.w(system, b" ")?;
            self.zero(system, from)?;
            return self.w(system, b")");
        }
        if f.kind == Kind::Bool {
            self.w(system, b" ")?;
            self.one(system, to)?;
            self.w(system, b" ")?;
            self.zero(system, to)?;
            return self.w(system, b")");
        }
        if t.kind == Kind::Complex && (f.kind == Kind::Int || f.kind == Kind::Float) {
            if self.types.plain(from) != t.inner {
                self.w(system, b")")?;
            }
            self.w(system, b" ")?;
            self.zero(system, t.inner)?;
            return self.w(system, b")");
        }
        if t.kind == Kind::Complex && f.kind == Kind::Imaginary {
            if f.inner != t.inner {
                self.w(system, b")")?;
            }
            return self.w(system, b")");
        }
        if f.kind == Kind::Complex && t.kind == Kind::Float {
            if f.inner != self.types.plain(to) {
                return self.w(system, b"))");
            }
            return self.w(system, b")");
        }
        if f.kind == Kind::Complex && t.kind == Kind::Int {
            return self.w(system, b"))");
        }
        if f.kind == Kind::Complex && t.kind == Kind::Imaginary {
            if f.inner != t.inner {
                return self.w(system, b"))");
            }
            return self.w(system, b")");
        }
        if self.types.target.pointer > self.types.target.long
            && f.kind == Kind::Int
            && !f.intcap
            && (t.kind == Kind::Pointer || t.intcap)
        {
            return self.w(system, b")))");
        }
        self.w(system, b")")
    }

    pub fn common(&self, a: u32, b: u32) -> u32 {
        let x = self.types.get(a);
        let y = self.types.get(b);
        if x.kind == Kind::Complex
            || y.kind == Kind::Complex
            || x.kind == Kind::Imaginary
            || y.kind == Kind::Imaginary
        {
            let rx = if x.kind == Kind::Complex || x.kind == Kind::Imaginary {
                self.types.plain(x.inner)
            } else if x.kind == Kind::Float {
                self.types.plain(a)
            } else {
                F32
            };
            let ry = if y.kind == Kind::Complex || y.kind == Kind::Imaginary {
                self.types.plain(y.inner)
            } else if y.kind == Kind::Float {
                self.types.plain(b)
            } else {
                F32
            };
            if rx == F128 || ry == F128 {
                return CF128;
            }
            if rx == F64 || ry == F64 {
                return CF64;
            }
            return CF32;
        }
        if x.kind == Kind::Float || y.kind == Kind::Float {
            if x.kind != Kind::Float {
                return b;
            }
            if y.kind != Kind::Float {
                return a;
            }
            return if y.size > x.size { b } else { a };
        }
        let a = self.promote(a);
        let b = self.promote(b);
        if a == b {
            return a;
        }
        let x = self.types.get(a);
        let y = self.types.get(b);
        if x.signed == y.signed {
            if x.size != y.size {
                return if x.size > y.size { a } else { b };
            }
            if x.word || y.word {
                return if y.word { b } else { a };
            }
            return if y.spelling != 0 { b } else { a };
        }
        let (u, s) = if x.signed { (b, a) } else { (a, b) };
        let ue = self.types.get(u);
        let se = self.types.get(s);
        if ue.size >= se.size {
            if ue.size == se.size && se.word && !ue.word {
                return USIZE;
            }
            if ue.size == se.size && se.spelling != 0 && ue.spelling == 0 && !ue.word {
                let a = self.types.aliases();
                if a[0].0 == se.spelling {
                    return a[1].3;
                }
                return u;
            }
            return u;
        }
        s
    }

    pub fn condition(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        self.deeper()?;
        let r = self.condition_node(system, nodes, index);
        self.depth -= 1;
        r
    }

    pub fn construct(&mut self, w: &[u8]) -> Fault {
        let what: &[u8] = match w {
            b"elvis" => b"`?:` with the middle operand left out",
            b"generic" => b"`_Generic`",
            b"compound-literal" => b"compound literals",
            b"va-arg" => b"variable arguments (`va_arg`)",
            b"label-address" => b"labels as values (`&&label`)",
            b"offsetof" => b"`__builtin_offsetof`",
            b"types-compatible?" => b"`__builtin_types_compatible_p`",
            b"asm" => b"`asm` in an expression",
            b"wide" | b"utf16" | b"utf32" => b"wide string literals",
            b"utf8" => b"`u8` string literals",
            b"hex" => b"hexadecimal floating constants",
            _ => w,
        };
        self.uncovered(&[what])
    }

    pub fn decay(&mut self, t: u32) -> Result<u32, Fault> {
        let e = self.types.get(t);
        if e.kind == Kind::Array || e.kind == Kind::Vla || e.kind == Kind::Fam {
            return self.types.pointer(e.inner);
        }
        if e.kind == Kind::Function {
            return self.types.pointer(t);
        }
        Ok(t)
    }

    pub fn effect(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        if self.is_later(index) {
            return self.w(system, b"(begin)");
        }
        self.deeper()?;
        let r = self.effect_node(system, nodes, index);
        self.depth -= 1;
        r
    }

    pub fn emit(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        self.deeper()?;
        let r = self.emit_node(system, nodes, index);
        self.depth -= 1;
        r
    }

    pub fn expression_statement(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        self.later_count = 0;
        let calls = self.has_call(system, nodes, index)?;
        if !calls && head(system, nodes, index)?.is_some() {
            let mut c = child(system, nodes, index, 1)?;
            while c != NO_NODE {
                self.find_later(system, nodes, c, index)?;
                c = next(system, nodes, c)?;
            }
        }
        if self.later_count == 0 {
            return self.effect(system, nodes, index);
        }
        let n = self.later_count;
        let mut later = [NO_NODE; LATER];
        later[..n].copy_from_slice(&self.later[..n]);
        self.w(system, b"(begin ")?;
        self.effect(system, nodes, index)?;
        self.later_count = 0;
        let mut i = 0;
        while i < n {
            self.w(system, b" ")?;
            self.effect(system, nodes, later[i])?;
            i += 1;
        }
        self.w(system, b")")
    }

    pub fn initializer(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        init: u32,
        ty: u32,
        constant: bool,
    ) -> Result<(), Fault> {
        self.deeper()?;
        let r = self.initializer_node(system, nodes, init, ty, constant);
        self.depth -= 1;
        r
    }

    pub fn is_statement(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(false),
        };
        Ok(match h.get() {
            b"local" | b"while" | b"do-while" | b"for" | b"switch" | b"return" | b"goto"
            | b"label" | b"break" | b"continue" | b"loc" | b"case" | b"case-range" | b"default"
            | b"asm" | b"goto-indirect" | b"local-label" | b"static-assert" => true,
            b"if" => {
                let a = child(system, nodes, index, 1)?;
                let b = next(system, nodes, a)?;
                next(system, nodes, b)? == NO_NODE
            }
            b"begin" => {
                let mut c = child(system, nodes, index, 1)?;
                while c != NO_NODE {
                    if self.is_statement(system, nodes, c)? {
                        return Ok(true);
                    }
                    c = next(system, nodes, c)?;
                }
                false
            }
            _ => false,
        })
    }

    pub fn literal(&mut self, system: &mut System, t: u32, v: i128) -> Result<(), Fault> {
        let e = self.types.get(t);
        match e.kind {
            Kind::Bool => self.w(system, if v != 0 { b"true" } else { b"false" }),
            Kind::Pointer => {
                if v != 0 {
                    let uv = self.wrap(USIZE, v);
                    self.w(system, b"(cast ")?;
                    self.spell(system, t)?;
                    if self.types.target.pointer > self.types.target.long {
                        self.w(
                            system,
                            b" (cap-with-address (cast (ptr u8) nil) (the usize ",
                        )?;
                        self.number(system, uv)?;
                        return self.w(system, b")))");
                    }
                    self.w(system, b" (the usize ")?;
                    self.number(system, uv)?;
                    return self.w(system, b"))");
                }
                self.null(system, t)
            }
            Kind::Float => {
                self.w(system, b"(the ")?;
                self.spell(system, t)?;
                self.w(system, b" ")?;
                self.number(system, v)?;
                self.w(system, b".0)")
            }
            Kind::Complex => {
                self.w(system, b"(complex-make ")?;
                self.literal(system, e.inner, v)?;
                self.w(system, b" ")?;
                self.zero(system, e.inner)?;
                self.w(system, b")")
            }
            _ if e.enumeration => {
                self.w(system, b"(cast ")?;
                self.spell(system, t)?;
                self.w(system, b" ")?;
                self.literal(system, self.types.plain(t), v)?;
                self.w(system, b")")
            }
            _ => {
                let v = self.wrap(t, v);
                self.w(system, b"(the ")?;
                self.spell(system, t)?;
                self.w(system, b" ")?;
                self.number(system, v)?;
                self.w(system, b")")
            }
        }
    }

    pub fn mention(&mut self, system: &mut System, name: &Name, ft: u32) -> Result<(), Fault> {
        self.reach_use(name.get());
        if !self.quiet && self.is_left_out(name.get()) {
            return Err(self.uncovered(&[
                b"a use of `",
                name.get(),
                b"`, a header's function left out because its body is not covered",
            ]));
        }
        if self.quiet || self.decls.marked(system, name, true)? {
            return Ok(());
        }
        self.decls.mark(system, name, true)?;
        if self.decls.marked(system, name, false)? {
            return self.declaration(system, name, ft);
        }
        self.external(system, name, ft)
    }

    pub fn one(&mut self, system: &mut System, t: u32) -> Result<(), Fault> {
        let e = self.types.get(t);
        if e.kind == Kind::Complex {
            self.w(system, b"(complex-make ")?;
            self.one(system, e.inner)?;
            self.w(system, b" ")?;
            self.zero(system, e.inner)?;
            return self.w(system, b")");
        }
        self.w(system, b"(the ")?;
        self.spell(system, t)?;
        self.w(
            system,
            if e.kind == Kind::Float {
                b" 1.0)"
            } else {
                b" 1)"
            },
        )
    }

    pub fn open(&mut self, system: &mut System, from: u32, to: u32) -> Result<(), Fault> {
        if self.unconverted(from, to) {
            return Ok(());
        }
        let f = self.types.get(from);
        let t = self.types.get(to);
        if f.kind == Kind::Pointer && t.kind == Kind::Pointer {
            let a = self.types.get(f.inner).kind == Kind::Function;
            let b = self.types.get(t.inner).kind == Kind::Function;
            let void_side = self.types.get(f.inner).kind == Kind::Void
                || self.types.get(t.inner).kind == Kind::Void;
            if a != b && !void_side && !self.cpp {
                return Err(self
                    .uncovered(&[b"a conversion between a function pointer and a data pointer"]));
            }
        }
        if f.kind == Kind::Label || t.kind == Kind::Label {
            return Err(self.uncovered(&[
                b"a label address (`&&label`) used other than kept in a local and jumped to",
            ]));
        }
        if self.cpp_open(system, from, &f, &t, to)? {
            return Ok(());
        }
        if t.kind == Kind::Void {
            return self.w(system, b"(begin ");
        }
        if t.kind == Kind::Bool {
            return self.w(system, b"(ne ");
        }
        if f.kind == Kind::Bool {
            return self.w(system, b"(if ");
        }
        if t.kind == Kind::Complex && (f.kind == Kind::Int || f.kind == Kind::Float) {
            self.w(system, b"(complex-make ")?;
            if self.types.plain(from) != t.inner {
                self.w(system, b"(cast ")?;
                self.spell(system, t.inner)?;
                self.w(system, b" ")?;
            }
            return Ok(());
        }
        if t.kind == Kind::Complex && f.kind == Kind::Imaginary {
            self.w(system, b"(complex-make ")?;
            self.zero(system, t.inner)?;
            self.w(system, b" ")?;
            if f.inner != t.inner {
                self.w(system, b"(cast ")?;
                self.spell(system, t.inner)?;
                self.w(system, b" ")?;
            }
            return Ok(());
        }
        if f.kind == Kind::Complex && t.kind == Kind::Float {
            let cast_to = self.types.unqualified(to)?;
            if f.inner != self.types.plain(to) {
                self.w(system, b"(cast ")?;
                self.spell(system, cast_to)?;
                self.w(system, b" (complex-real ")?;
            } else {
                self.w(system, b"(complex-real ")?;
            }
            return Ok(());
        }
        if f.kind == Kind::Complex && t.kind == Kind::Int {
            let cast_to = self.types.unqualified(to)?;
            self.w(system, b"(cast.trap ")?;
            self.spell(system, cast_to)?;
            return self.w(system, b" (complex-real ");
        }
        if f.kind == Kind::Complex && t.kind == Kind::Imaginary {
            if f.inner != t.inner {
                self.w(system, b"(cast ")?;
                self.spell(system, t.inner)?;
                self.w(system, b" (complex-imag ")?;
            } else {
                self.w(system, b"(complex-imag ")?;
            }
            return Ok(());
        }
        if self.types.target.pointer > self.types.target.long
            && f.kind == Kind::Int
            && !f.intcap
            && (t.kind == Kind::Pointer || t.intcap)
        {
            let cast_to = self.types.unqualified(to)?;
            self.w(system, b"(cast ")?;
            self.spell(system, cast_to)?;
            return self.w(
                system,
                b" (cap-with-address (cast (ptr u8) nil) (cast usize ",
            );
        }
        let head: &[u8] = match (f.kind, t.kind) {
            (Kind::Int, Kind::Int) => b"(cast ",
            (Kind::Int, Kind::Float) => b"(cast ",
            (Kind::Float, Kind::Int) => b"(cast.trap ",
            (Kind::Pointer, Kind::Pointer)
            | (Kind::Int, Kind::Pointer)
            | (Kind::Pointer, Kind::Int) => b"(cast ",
            (Kind::Float, Kind::Float)
            | (Kind::Complex, Kind::Complex)
            | (Kind::Imaginary, Kind::Imaginary)
            | (Kind::Imaginary, Kind::Float)
            | (Kind::Float, Kind::Imaginary) => b"(cast ",
            _ => {
                let fk: &[u8] = match f.kind {
                    Kind::Void => b"void",
                    Kind::Int => b"int",
                    Kind::Float => b"float",
                    Kind::Complex => b"complex",
                    Kind::Imaginary => b"imaginary",
                    Kind::Pointer => b"ptr",
                    Kind::Array => b"array",
                    Kind::Record => b"record",
                    Kind::Union => b"union",
                    Kind::Function => b"fn",
                    _ => b"other",
                };
                let tk: &[u8] = match t.kind {
                    Kind::Void => b"void",
                    Kind::Int => b"int",
                    Kind::Float => b"float",
                    Kind::Complex => b"complex",
                    Kind::Imaginary => b"imaginary",
                    Kind::Pointer => b"ptr",
                    Kind::Array => b"array",
                    Kind::Record => b"record",
                    Kind::Union => b"union",
                    Kind::Function => b"fn",
                    _ => b"other",
                };
                return Err(self.uncovered(&[b"this conversion (", fk, b" -> ", tk, b")"]));
            }
        };
        let cast_to = self.types.unqualified(to)?;
        self.w(system, head)?;
        self.spell(system, cast_to)?;
        self.w(system, b" ")
    }

    pub fn operator(&self, op: &[u8], t: u32) -> Name {
        let e = self.types.get(t);
        if e.kind == Kind::Complex {
            let mut s = Text::new();
            s.put(b"complex-");
            s.put(op);
            return match Name::from(s.get()) {
                Some(n) => n,
                None => Name::new(),
            };
        }
        let mut s = Text::new();
        s.put(op);
        match op {
            b"add" | b"sub" | b"mul" => {
                if e.kind == Kind::Float || !e.signed || self.flags.wrapv {
                    s.put(b".wrap");
                } else {
                    s.put(b".trap");
                }
            }
            b"div" | b"rem" if e.kind != Kind::Float => s.put(b".trap"),
            _ => {}
        }
        match Name::from(s.get()) {
            Some(n) => n,
            None => Name::new(),
        }
    }

    pub fn place(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        if index == self.subst_node && index != NO_NODE {
            self.w(system, b"(deref ")?;
            let s = self.subst;
            self.w(system, s.get())?;
            return self.w(system, b")");
        }
        let n = get(system, nodes, index)?;
        if n.kind == Atom::Symbol {
            let s = match symbol(system, nodes, index)? {
                Some(s) => s,
                None => return Err(self.uncovered(&[b"a symbol"])),
            };
            if let Some(l) = self.local(&s) {
                return self.w(system, l.cap.get());
            }
            return match self.decls.find(system, &s)? {
                Some(e) if e.meaning == Meaning::Global || e.meaning == Meaning::ConstGlobal => {
                    self.w(system, e.cap.get())
                }
                Some(e) if e.meaning == Meaning::Function => {
                    let cn = self.callee_name(system, &s)?;
                    self.w(system, cn.get())
                }
                Some(e) if e.meaning == Meaning::Constant && self.types.is_enumeration(e.ty) => {
                    self.w(system, e.cap.get())
                }
                Some(e) if e.meaning == Meaning::Constant => {
                    self.literal(system, I32, e.value as i128)
                }
                _ => Err(self.uncovered(&[b"`", s.get(), b"` as a value"])),
            };
        }
        if n.kind == Atom::Text || n.kind == Atom::Bytes {
            return self.string(system, nodes, index);
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Err(self.uncovered(&[b"a place that is not a list"])),
        };
        let a = child(system, nodes, index, 1)?;
        let b = next(system, nodes, a)?;
        match h.get() {
            b"meta" => self.place(system, nodes, b),
            b"member-access" => {
                let mp = self.type_of(system, nodes, b)?;
                let fty = self.types.get(mp).inner;
                if fty == 0 {
                    return Err(self.uncovered(&[b"pointer-to-member access"]));
                }
                let fptr = self.types.pointer(fty)?;
                self.w(system, b"(deref (cast ")?;
                self.spell(system, fptr)?;
                self.w(system, b" (addr-of (index (cast (ptr u8) ")?;
                if is_head(system, nodes, a, b"deref")? {
                    let p = child(system, nodes, a, 1)?;
                    self.emit(system, nodes, p)?;
                } else {
                    self.w(system, b"(addr-of ")?;
                    self.place(system, nodes, a)?;
                    self.w(system, b")")?;
                }
                self.w(system, b") ")?;
                self.value(system, nodes, b, ISIZE)?;
                self.w(system, b"))))")
            }
            b"generic" => {
                let s = self.select(system, nodes, index)?;
                self.place(system, nodes, s)
            }
            b"pretty-function" => self.string_bytes(system, b"fn"),
            b"wide" | b"utf16" | b"utf32" => {
                let elem = self.wide_element(h.get());
                self.wide_string(system, nodes, a, elem)
            }
            b"deref" => {
                let x = self.type_of(system, nodes, a)?;
                let xk = self.types.get(x).kind;
                if xk == Kind::Array || xk == Kind::Vla || xk == Kind::Fam {
                    self.w(system, b"(index ")?;
                    self.place(system, nodes, a)?;
                    return self.w(system, b" 0)");
                }
                self.w(system, b"(deref ")?;
                self.emit(system, nodes, a)?;
                self.w(system, b")")
            }
            b"index" => {
                let x = self.type_of(system, nodes, a)?;
                let (base, at) = if self.types.is_integer(x) {
                    (b, a)
                } else {
                    (a, b)
                };
                let bt = self.type_of(system, nodes, base)?;
                let bk = self.types.get(bt).kind;
                self.w(system, b"(index ")?;
                if bk == Kind::Array || bk == Kind::Vla || bk == Kind::Fam {
                    self.place(system, nodes, base)?;
                } else {
                    self.emit(system, nodes, base)?;
                }
                self.w(system, b" ")?;
                let it = self.type_of(system, nodes, at)?;
                let it = self.promote(it);
                self.value(system, nodes, at, it)?;
                self.w(system, b")")
            }
            b"field" => {
                let x = self.type_of(system, nodes, a)?;
                let mut path = [Name::new(); 12];
                let plen = if let Some(f) = symbol(system, nodes, b)? {
                    match self.resolve_field_path(system, x, &f, &mut path, 0)? {
                        Some((_, n)) => n,
                        None => 0,
                    }
                } else {
                    0
                };
                let mut i = 0;
                while i <= plen {
                    self.w(system, b"(field ")?;
                    i += 1;
                }
                self.place(system, nodes, a)?;
                i = 0;
                while i < plen {
                    self.w(system, b" ")?;
                    self.w(system, path[i].get())?;
                    self.w(system, b")")?;
                    i += 1;
                }
                self.w(system, b" ")?;
                self.raw(system, nodes, b)?;
                self.w(system, b")")
            }
            b"compound-literal" => {
                let ct = self.compound_type(system, nodes, index)?;
                self.w(system, b"(compound-lit ")?;
                self.spell(system, ct)?;
                self.w(system, b" ")?;
                self.compound(system, nodes, index, ct)?;
                self.w(system, b")")
            }
            b"make" => {
                let ct = self.ctype(system, nodes, a)?;
                self.w(system, b"(compound-lit ")?;
                self.spell(system, ct)?;
                self.w(system, b" ")?;
                self.emit(system, nodes, index)?;
                self.w(system, b")")
            }
            b"call" => {
                let f = child(system, nodes, index, 1)?;
                if let Some(s) = symbol(system, nodes, f)?
                    && s.is(b"__builtin_no_change_bounds")
                {
                    let arg = next(system, nodes, f)?;
                    return self.place(system, nodes, arg);
                }
                Err(self.uncovered(&[b"assignment to something that is not a place"]))
            }
            _ => Err(self.uncovered(&[b"assignment to something that is not a place"])),
        }
    }

    pub fn promote(&self, t: u32) -> u32 {
        if self.types.is_enumeration(t) {
            return self.promote(self.types.plain(t));
        }
        let e = self.types.get(t);
        if e.kind == Kind::Bool || (e.kind == Kind::Int && e.size < 4) {
            return I32;
        }
        t
    }

    pub fn pure(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        if index == NO_NODE {
            return Ok(true);
        }
        if index == self.subst_node {
            return Ok(true);
        }
        if self.is_later(index) {
            return Ok(true);
        }
        if let Some(h) = head(system, nodes, index)? {
            if h.is(b"if") {
                let a = child(system, nodes, index, 1)?;
                let b = next(system, nodes, a)?;
                let c = next(system, nodes, b)?;
                if let Some(cv) = self.constant_value(system, nodes, a)? {
                    return self.pure(system, nodes, if cv != 0 { b } else { c });
                }
            }
            if h.is(b"call") {
                if let Some(bn) = self.builtin_name(system, nodes, index)?
                    && self.builtin_constant(system, nodes, &bn, index)?.is_some()
                {
                    return Ok(true);
                }
                let f = child(system, nodes, index, 1)?;
                if !self.cpp
                    && let Some(callee) = symbol(system, nodes, f)?
                    && self.find_const_fn(&callee).is_some()
                {
                    let mut arg = next(system, nodes, f)?;
                    while arg != NO_NODE {
                        if !self.pure(system, nodes, arg)? {
                            return Ok(false);
                        }
                        arg = next(system, nodes, arg)?;
                    }
                    return Ok(true);
                }
                if self.cpp
                    && let Some(callee) = symbol(system, nodes, f)?
                    && self.cpp_numeric_limits_constant(callee.get()).is_some()
                {
                    return Ok(true);
                }
            }
            if effectful(h.get()) || self.is_statement(system, nodes, index)? {
                return Ok(false);
            }
            let mut c = child(system, nodes, index, 1)?;
            while c != NO_NODE {
                if !self.pure(system, nodes, c)? {
                    return Ok(false);
                }
                c = next(system, nodes, c)?;
            }
        }
        Ok(true)
    }

    pub fn type_of(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Fault> {
        match self.type_of_place(system, nodes, index) {
            Ok(t) => self.types.unqualified(t),
            Err(e) => Err(e),
        }
    }

    pub fn type_of_place(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Fault> {
        self.deeper()?;
        let r = self.type_of_node(system, nodes, index);
        self.depth -= 1;
        r
    }

    pub fn unconverted(&self, from: u32, to: u32) -> bool {
        if from == to {
            return true;
        }
        if self.types.is_enumeration(from) || self.types.is_enumeration(to) {
            return false;
        }
        self.types.plain(from) == self.types.plain(to) || self.same(from, to)
    }

    pub fn unsigned_shl_end(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        amount: u32,
        t: u32,
        shift: &Name,
    ) -> Result<(), Fault> {
        if shift.get().is_empty() {
            self.w(system, b" ")?;
            self.value(system, nodes, amount, t)?;
            return self.w(system, b")");
        }
        self.w(system, b" (shr.trap (not ")?;
        self.zero(system, t)?;
        self.w(system, b") ")?;
        self.w(system, shift.get())?;
        self.w(system, b")) ")?;
        self.w(system, shift.get())?;
        self.w(system, b"))")
    }

    pub fn unsigned_shl_start(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        amount: u32,
        t: u32,
    ) -> Result<Name, Fault> {
        let width = self.types.get(t).size as i128 * 8;
        if let Some(k) = self.constant_value(system, nodes, amount)?
            && k >= 0
            && k < width
        {
            self.w(system, b"(shl.mask ")?;
            return Ok(Name::new());
        }
        let name = self.tag(b"shift", b"");
        self.w(system, b"(let [")?;
        self.w(system, name.get())?;
        self.w(system, b" ")?;
        self.value(system, nodes, amount, t)?;
        self.w(system, b"] (shl.trap (and ")?;
        Ok(name.name())
    }

    pub fn value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        to: u32,
    ) -> Result<(), Fault> {
        if self.cpp_value(system, nodes, index, to)? {
            return Ok(());
        }
        let t = self.types.get(to);
        if t.enumeration
            && let Some(s) = symbol(system, nodes, index)?
            && self.local(&s).is_none()
            && let Some(e) = self.decls.find(system, &s)?
            && e.meaning == Meaning::Constant
            && e.ty == to
        {
            return self.w(system, e.cap.get());
        }
        if t.kind == Kind::Int
            || t.kind == Kind::Float
            || t.kind == Kind::Complex
            || t.kind == Kind::Imaginary
            || t.kind == Kind::Pointer
            || t.kind == Kind::Bool
        {
            let from = self.type_of(system, nodes, index)?;
            if self.cpp
                && t.kind == Kind::Pointer
                && t.owner == 0
                && self.types.get(from).kind == Kind::Pointer
                && self.types.get(self.types.get(from).inner).kind == Kind::Void
                && is_head(system, nodes, index, b"cast")?
            {
                let c2 = child(system, nodes, index, 2)?;
                if self.constant_value(system, nodes, c2)? == Some(0) {
                    return self.w(system, b"nil");
                }
            }
            if self.types.is_integer(from)
                && !self.is_layout(system, nodes, index)?
                && let Some(v) = self.constant_value(system, nodes, index)?
            {
                if t.kind == Kind::Pointer && t.owner != 0 {
                    let inner_ty = self.types.unqualified(t.inner)?;
                    let need_the = self.types.get(inner_ty).kind == Kind::Pointer;
                    self.w(system, b"(let [^:mut __cap_ref ")?;
                    if need_the {
                        self.w(system, b"(the ")?;
                        self.spell(system, inner_ty)?;
                        self.w(system, b" ")?;
                    }
                    self.literal(system, t.inner, v)?;
                    if need_the {
                        self.w(system, b")")?;
                    }
                    self.w(
                        system,
                        if t.owner == crate::typing::cpp::READ {
                            b"] (borrow __cap_ref))"
                        } else {
                            b"] (borrow-mut __cap_ref))"
                        },
                    )?;
                    return Ok(());
                }
                return self.literal(system, to, v);
            }
            let from = self.decay(from)?;
            let from_e = self.types.get(from);
            let inner_e = self.types.get(t.inner);
            let same_int_layout = from_e.kind == Kind::Int
                && inner_e.kind == Kind::Int
                && from_e.size == inner_e.size
                && from_e.signed == inner_e.signed
                && from_e.intcap == inner_e.intcap;
            if t.kind == Kind::Pointer
                && t.owner != 0
                && (self.types.plain(from) == self.types.plain(t.inner) || same_int_layout)
            {
                let need_cast = self.types.plain(from) != self.types.plain(t.inner);
                let bw: &[u8] = if t.owner == crate::typing::cpp::READ {
                    b"borrow"
                } else {
                    b"borrow-mut"
                };
                if need_cast {
                    self.w(system, b"(cast ")?;
                    self.spell(system, to)?;
                    self.w(system, b" ")?;
                }
                if is_head(system, nodes, index, b"set!")? {
                    let lhs = child(system, nodes, index, 1)?;
                    self.w(system, b"(begin ")?;
                    self.emit(system, nodes, index)?;
                    self.w(system, b" (")?;
                    self.w(system, bw)?;
                    self.w(system, b" ")?;
                    self.place(system, nodes, lhs)?;
                    self.w(system, b"))")?;
                    if need_cast {
                        self.w(system, b")")?;
                    }
                    return Ok(());
                }
                if is_head(system, nodes, index, b"begin")? {
                    let mut last = NO_NODE;
                    let mut c = child(system, nodes, index, 1)?;
                    while c != NO_NODE {
                        last = c;
                        c = next(system, nodes, c)?;
                    }
                    if last != NO_NODE
                        && (self.cpp_is_place(system, nodes, last)?
                            || is_head(system, nodes, last, b"set!")?)
                    {
                        self.w(system, b"(begin")?;
                        let mut c = child(system, nodes, index, 1)?;
                        while c != NO_NODE && c != last {
                            self.w(system, b" ")?;
                            self.emit(system, nodes, c)?;
                            c = next(system, nodes, c)?;
                        }
                        if is_head(system, nodes, last, b"set!")? {
                            let lhs = child(system, nodes, last, 1)?;
                            self.w(system, b" ")?;
                            self.emit(system, nodes, last)?;
                            self.w(system, b" (")?;
                            self.w(system, bw)?;
                            self.w(system, b" ")?;
                            self.place(system, nodes, lhs)?;
                            self.w(system, b"))")?;
                            if need_cast {
                                self.w(system, b")")?;
                            }
                            return Ok(());
                        }
                        self.w(system, b" (")?;
                        self.w(system, bw)?;
                        self.w(system, b" ")?;
                        self.place(system, nodes, last)?;
                        self.w(system, b"))")?;
                        if need_cast {
                            self.w(system, b")")?;
                        }
                        return Ok(());
                    }
                }
                if is_head(system, nodes, index, b"if")? {
                    let cond = child(system, nodes, index, 1)?;
                    let then = next(system, nodes, cond)?;
                    let els = next(system, nodes, then)?;
                    if els != NO_NODE
                        && self.cpp_is_place(system, nodes, then)?
                        && self.cpp_is_place(system, nodes, els)?
                    {
                        self.w(system, b"(if ")?;
                        self.condition(system, nodes, cond)?;
                        self.w(system, b" (")?;
                        self.w(system, bw)?;
                        self.w(system, b" ")?;
                        self.place(system, nodes, then)?;
                        self.w(system, b") (")?;
                        self.w(system, bw)?;
                        self.w(system, b" ")?;
                        self.place(system, nodes, els)?;
                        self.w(system, b"))")?;
                        if need_cast {
                            self.w(system, b")")?;
                        }
                        return Ok(());
                    }
                }
                if self.cpp_is_place(system, nodes, index)? {
                    self.w(system, b"(")?;
                    self.w(system, bw)?;
                    self.w(system, b" ")?;
                    self.place(system, nodes, index)?;
                    self.w(system, b")")?;
                    if need_cast {
                        self.w(system, b")")?;
                    }
                    return Ok(());
                }
                let inner_ty = self.types.unqualified(t.inner)?;
                let need_the = self.types.get(inner_ty).kind == Kind::Pointer;
                self.w(system, b"(let [^:mut __cap_ref ")?;
                if need_the {
                    self.w(system, b"(the ")?;
                    self.spell(system, inner_ty)?;
                    self.w(system, b" ")?;
                }
                self.emit(system, nodes, index)?;
                if need_the {
                    self.w(system, b")")?;
                }
                self.w(system, b"] (")?;
                self.w(system, bw)?;
                self.w(system, b" __cap_ref))")?;
                if need_cast {
                    self.w(system, b")")?;
                }
                return Ok(());
            }
            if t.kind == Kind::Bool {
                return self.condition(system, nodes, index);
            }
            if self.cpp
                && self.types.get(from).kind == Kind::Record
                && let Some(fld) = self.decls.nth_field(system, from, 0)?
                && self.decls.nth_field(system, from, 1)?.is_none()
                && (fld.ty == to || self.rank(fld.ty, to).is_some())
            {
                self.open(system, fld.ty, to)?;
                self.w(system, b"(field ")?;
                self.emit(system, nodes, index)?;
                self.w(system, b" ")?;
                self.w(system, fld.name.get())?;
                self.w(system, b")")?;
                return self.close(system, fld.ty, to);
            }
            self.open(system, from, to)?;
            self.emit(system, nodes, index)?;
            return self.close(system, from, to);
        }
        let from = self.type_of(system, nodes, index)?;
        if from == to {
            if self.types.get(to).kind == Kind::Array {
                return self.place(system, nodes, index);
            }
            return self.emit(system, nodes, index);
        }
        let from = self.decay(from)?;
        if from != to {
            if to == VOID {
                return self.effect(system, nodes, index);
            }
            if self.types.get(to).kind == Kind::Union {
                let mut exact = None;
                let mut conv = None;
                let mut fi = 0u32;
                while let Some(fld) = self.decls.nth_field(system, to, fi)? {
                    if fld.ty == from {
                        exact = Some(fld);
                        break;
                    }
                    if conv.is_none() && self.rank(from, fld.ty).is_some() {
                        conv = Some(fld);
                    }
                    fi += 1;
                }
                if let Some(fld) = exact.or(conv) {
                    self.w(system, b"(make ")?;
                    self.spell(system, to)?;
                    self.w(system, b" {:")?;
                    self.w(system, fld.name.get())?;
                    self.w(system, b" ")?;
                    self.value(system, nodes, index, fld.ty)?;
                    return self.w(system, b"})");
                }
            }
            if self.types.get(to).kind == Kind::Record {
                if let Some(fld) = self.decls.nth_field(system, to, 0)?
                    && self.decls.nth_field(system, to, 1)?.is_none()
                    && (fld.ty == from || self.rank(from, fld.ty).is_some())
                {
                    self.w(system, b"(make ")?;
                    self.spell(system, to)?;
                    self.w(system, b" {:")?;
                    self.w(system, fld.name.get())?;
                    self.w(system, b" ")?;
                    self.value(system, nodes, index, fld.ty)?;
                    return self.w(system, b"})");
                }
                if self.cpp && self.emit_variant_conversion(system, nodes, index, from, to)? {
                    return Ok(());
                }
                if self.cpp && self.emit_optional_conversion(system, nodes, index, from, to)? {
                    return Ok(());
                }
            }
            return Err(self.uncovered(&[b"a conversion between record, union or array types"]));
        }
        self.emit(system, nodes, index)
    }

    pub fn volatile_place(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u8, Fault> {
        let place = symbol(system, nodes, index)?.is_some()
            || is_head(system, nodes, index, b"deref")?
            || is_head(system, nodes, index, b"field")?
            || is_head(system, nodes, index, b"index")?;
        if !place {
            return Ok(0);
        }
        let t = self.type_of_place(system, nodes, index)?;
        if !self.types.is_volatile_leaf(t) {
            return Ok(0);
        }
        if self.types.is_volatile(t) {
            return Ok(1);
        }
        if self.types.is_atomic(t) {
            return Ok(ATOMIC_PLACE);
        }
        let mut base = index;
        while is_head(system, nodes, base, b"field")? || is_head(system, nodes, base, b"index")? {
            base = child(system, nodes, base, 1)?;
            let bt = self.type_of_place(system, nodes, base)?;
            if self.types.is_pointer(bt) {
                return Ok(0);
            }
            if self.types.is_volatile(bt) {
                return Ok(2);
            }
        }
        Ok(0)
    }

    pub fn volatile_view(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        let t = self.type_of(system, nodes, index)?;
        let v = self.types.volatile(t)?;
        let p = self.types.pointer(v)?;
        self.w(system, b"(cast ")?;
        self.spell(system, p)?;
        self.w(system, b" (addr-of ")?;
        self.place(system, nodes, index)?;
        self.w(system, b"))")
    }

    fn arithmetic(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        w: &[u8],
        a: u32,
        b: u32,
        t: u32,
    ) -> Result<(), Fault> {
        let k = self.types.get(t).kind;
        if k == Kind::Float && w == b"rem" {
            return Err(self.uncovered(&[b"`%` on floating values"]));
        }
        if k == Kind::Complex && w != b"add" && w != b"sub" && w != b"mul" && w != b"div" {
            return Err(self.uncovered(&[b"bitwise or remainder operator on `_Complex`"]));
        }
        let op = self.operator(w, t);
        self.w(system, b"(")?;
        self.w(system, op.get())?;
        self.w(system, b" ")?;
        self.value(system, nodes, a, t)?;
        self.w(system, b" ")?;
        self.value(system, nodes, b, t)?;
        self.w(system, b")")
    }

    fn array_initializer(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        init: u32,
        ty: u32,
        constant: bool,
    ) -> Result<(), Fault> {
        let t = self.types.get(ty);
        if t.kind != Kind::Fam && t.length == NO_LENGTH {
            return Err(self.uncovered(&[b"an initialized array of unknown length"]));
        }
        let first_el = first(system, nodes, init)?;
        if t.kind != Kind::Fam
            && first_el != NO_NODE
            && next(system, nodes, first_el)? == NO_NODE
            && (get(system, nodes, first_el)?.kind == Atom::Text
                || get(system, nodes, first_el)?.kind == Atom::Bytes)
        {
            let ie = self.types.get(t.inner);
            if ie.kind == Kind::Int && ie.size == 1 {
                return self.string_initializer(system, nodes, first_el, ty);
            }
        }
        if t.kind != Kind::Fam
            && first_el != NO_NODE
            && next(system, nodes, first_el)? == NO_NODE
            && !crate::typing::source::is_head(system, nodes, first_el, b"designate")?
            && self.is_aggregate(t.inner)
            && !is_vector(system, nodes, first_el)?
            && self.constant_value(system, nodes, first_el)? == Some(0)
        {
            return self.zero(system, ty);
        }
        let mut designated = false;
        let mut last: u64 = 0;
        let mut at: u64 = 0;
        let mut c = first(system, nodes, init)?;
        while c != NO_NODE {
            let mut span = 0;
            let mut sub = NO_NODE;
            let v = self.element(
                system,
                nodes,
                c,
                &mut at,
                &mut designated,
                &mut span,
                &mut sub,
            )?;
            at += span;
            if t.kind != Kind::Fam && at >= t.length {
                return Err(self.uncovered(&[b"an initializer past the end of its array"]));
            }
            if sub == NO_NODE && self.is_aggregate(t.inner) && !is_vector(system, nodes, v)? {
                let vk = get(system, nodes, v)?.kind;
                let is_char_str = (vk == Atom::Text || vk == Atom::Bytes) && {
                    let ie = self.types.get(t.inner);
                    ie.kind == Kind::Array && {
                        let ce = self.types.get(ie.inner);
                        ce.kind == Kind::Int && ce.size == 1
                    }
                };
                if !is_char_str {
                    let vt = self.type_of(system, nodes, v)?;
                    if vt != t.inner {
                        return Err(self.uncovered(&[b"initializers with braces left out"]));
                    }
                }
            }
            at += 1;
            if at > last {
                last = at;
            }
            c = next(system, nodes, c)?;
        }
        if last == 0 {
            return self.zero(system, ty);
        }
        self.w(system, b"(make ")?;
        self.spell(system, ty)?;
        let mut c = first(system, nodes, init)?;
        let mut i: u64 = 0;
        let count = if t.kind == Kind::Fam {
            last
        } else if last < t.length {
            t.length
        } else {
            last
        };
        while i < count {
            self.w(system, b" ")?;
            let mut v = NO_NODE;
            let mut has_nested = false;
            if designated {
                let mut k = first(system, nodes, init)?;
                let mut p: u64 = 0;
                let mut d = false;
                while k != NO_NODE {
                    let mut span = 0;
                    let mut sub = NO_NODE;
                    let x = self.element(system, nodes, k, &mut p, &mut d, &mut span, &mut sub)?;
                    if p <= i && i <= p + span {
                        if sub != NO_NODE {
                            has_nested = true;
                        } else {
                            v = x;
                            has_nested = false;
                        }
                    }
                    p += span + 1;
                    k = next(system, nodes, k)?;
                }
            } else {
                v = c;
                if c != NO_NODE {
                    c = next(system, nodes, c)?;
                }
            }
            if has_nested {
                let inner_e = self.types.get(t.inner);
                if inner_e.kind == Kind::Array {
                    self.w(system, b"(make ")?;
                    self.spell(system, t.inner)?;
                    let mut j: u64 = 0;
                    while j < inner_e.length {
                        self.w(system, b" ")?;
                        let mut jv = NO_NODE;
                        let mut k = first(system, nodes, init)?;
                        let mut p: u64 = 0;
                        let mut d = false;
                        while k != NO_NODE {
                            let mut span = 0;
                            let mut sub = NO_NODE;
                            let x = self
                                .element(system, nodes, k, &mut p, &mut d, &mut span, &mut sub)?;
                            if p <= i
                                && i <= p + span
                                && sub != NO_NODE
                                && is_head(system, nodes, sub, b"at")?
                            {
                                let sk = child(system, nodes, sub, 1)?;
                                if let Some(sv) = self.constant_value(system, nodes, sk)?
                                    && sv >= 0
                                {
                                    let lo = sv as u64;
                                    let shi = next(system, nodes, sk)?;
                                    let hi = if shi != NO_NODE {
                                        match self.constant_value(system, nodes, shi)? {
                                            Some(hv) if hv >= sv => hv as u64,
                                            _ => lo,
                                        }
                                    } else {
                                        lo
                                    };
                                    if lo <= j && j <= hi {
                                        jv = x;
                                    }
                                }
                            }
                            p += span + 1;
                            k = next(system, nodes, k)?;
                        }
                        if jv == NO_NODE {
                            self.zero(system, inner_e.inner)?;
                        } else {
                            self.initializer(system, nodes, jv, inner_e.inner, constant)?;
                        }
                        j += 1;
                    }
                    self.w(system, b")")?;
                } else if inner_e.kind == Kind::Record || inner_e.kind == Kind::Union {
                    self.w(system, b"(make ")?;
                    self.spell(system, t.inner)?;
                    self.w(system, b" {")?;
                    let mut sw = 0usize;
                    let mut k = first(system, nodes, init)?;
                    let mut p: u64 = 0;
                    let mut d = false;
                    while k != NO_NODE {
                        let mut span = 0;
                        let mut sub = NO_NODE;
                        let x =
                            self.element(system, nodes, k, &mut p, &mut d, &mut span, &mut sub)?;
                        if p <= i
                            && i <= p + span
                            && sub != NO_NODE
                            && let Some(fsym) = symbol(system, nodes, sub)?
                            && fsym.length > 1
                            && let Some(fname) = Name::from(&fsym.get()[1..])
                            && let Some(fld) = self.decls.field(system, t.inner, &fname)?
                        {
                            if sw > 0 {
                                self.w(system, b", ")?;
                            }
                            self.w(system, b":")?;
                            self.w(system, fname.get())?;
                            self.w(system, b" ")?;
                            self.initializer(system, nodes, x, fld.ty, constant)?;
                            sw += 1;
                        }
                        p += span + 1;
                        k = next(system, nodes, k)?;
                    }
                    self.w(system, b"})")?;
                } else {
                    return Err(self.uncovered(&[b"this designator"]));
                }
            } else if v == NO_NODE {
                self.zero(system, t.inner)?;
            } else {
                self.initializer(system, nodes, v, t.inner, constant)?;
            }
            i += 1;
        }
        self.w(system, b")")
    }

    fn assignment_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        w: &[u8],
    ) -> Result<(), Fault> {
        let a = child(system, nodes, index, 1)?;
        let p = if w == b"set-op!" {
            next(system, nodes, a)?
        } else {
            a
        };
        let pure = self.pure(system, nodes, p)?;
        let saved_node = self.subst_node;
        let saved = self.subst;
        if !pure {
            let mut lift = p;
            while let Some(h) = head(system, nodes, lift)? {
                if h.is(b"field") {
                    lift = child(system, nodes, lift, 1)?;
                } else if h.is(b"meta") {
                    let m = child(system, nodes, lift, 1)?;
                    lift = next(system, nodes, m)?;
                } else {
                    break;
                }
            }
            let t = self.tag(b"t", b"");
            self.w(system, b"(let [")?;
            self.w(system, t.get())?;
            self.w(system, b" (addr-of ")?;
            self.place(system, nodes, lift)?;
            self.w(system, b")] ")?;
            self.subst_node = lift;
            self.subst = t.name();
        }
        let vol = self.volatile_place(system, nodes, p)?;
        let res = if w == b"post-inc" || w == b"post-dec" {
            let t = self.tag(b"t", b"");
            self.w(system, b"(let [")?;
            self.w(system, t.get())?;
            self.w(system, b" ")?;
            match vol {
                0 => self.place(system, nodes, p)?,
                1 => {
                    self.w(system, b"(deref ")?;
                    self.place(system, nodes, p)?;
                    self.w(system, b")")?;
                }
                _ => {
                    self.w(system, b"(deref ")?;
                    self.volatile_view(system, nodes, p)?;
                    self.w(system, b")")?;
                }
            }
            self.w(system, b"] ")?;
            self.effect(system, nodes, index)?;
            self.w(system, b" ")?;
            self.w(system, t.get())?;
            self.w(system, b")")
        } else if vol == ATOMIC_PLACE {
            self.effect(system, nodes, index)
        } else {
            self.w(system, b"(begin ")?;
            self.effect(system, nodes, index)?;
            self.w(system, b" ")?;
            match vol {
                0 => self.place(system, nodes, p)?,
                1 => {
                    self.w(system, b"(deref ")?;
                    self.place(system, nodes, p)?;
                    self.w(system, b")")?;
                }
                _ => {
                    self.w(system, b"(deref ")?;
                    self.volatile_view(system, nodes, p)?;
                    self.w(system, b")")?;
                }
            }
            self.w(system, b")")
        };
        if !pure && res.is_ok() {
            self.w(system, b")")?;
        }
        self.subst_node = saved_node;
        self.subst = saved;
        res
    }

    fn condition_node(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        let h = head(system, nodes, index)?;
        let a = child(system, nodes, index, 1)?;
        let b = next(system, nodes, a)?;
        if let Some(h) = h {
            let w = h.get();
            if w == b"and-then" {
                if let Some(cv) = self.constant_value(system, nodes, a)? {
                    if cv == 0 {
                        return self.w(system, b"false");
                    }
                    return self.condition(system, nodes, b);
                }
                self.w(system, b"(if ")?;
                self.condition(system, nodes, a)?;
                self.w(system, b" ")?;
                self.condition(system, nodes, b)?;
                return self.w(system, b" false)");
            }
            if w == b"or-else" {
                if let Some(cv) = self.constant_value(system, nodes, a)? {
                    if cv != 0 {
                        return self.w(system, b"true");
                    }
                    return self.condition(system, nodes, b);
                }
                self.w(system, b"(if ")?;
                self.condition(system, nodes, a)?;
                self.w(system, b" true ")?;
                self.condition(system, nodes, b)?;
                return self.w(system, b")");
            }
            if comparison(w) {
                let x = self.type_of(system, nodes, a)?;
                let x = self.decay(x)?;
                let y = self.type_of(system, nodes, b)?;
                let y = self.decay(y)?;
                let t = if self.types.is_pointer(x) {
                    x
                } else if self.types.is_pointer(y) {
                    y
                } else {
                    self.common(x, y)
                };
                if self.types.get(t).kind == Kind::Complex {
                    if w != b"eq" && w != b"ne" {
                        return Err(self.uncovered(&[b"ordered comparison on `_Complex`"]));
                    }
                    let la = self.tag(b"cx", b"");
                    let lb = self.tag(b"cx", b"");
                    self.w(system, b"(let [")?;
                    self.w(system, la.get())?;
                    self.w(system, b" ")?;
                    self.value(system, nodes, a, t)?;
                    self.w(system, b", ")?;
                    self.w(system, lb.get())?;
                    self.w(system, b" ")?;
                    self.value(system, nodes, b, t)?;
                    self.w(system, b"] (if (")?;
                    self.w(system, w)?;
                    self.w(system, b" (complex-real ")?;
                    self.w(system, la.get())?;
                    self.w(system, b") (complex-real ")?;
                    self.w(system, lb.get())?;
                    if w == b"eq" {
                        self.w(system, b")) (eq (complex-imag ")?;
                        self.w(system, la.get())?;
                        self.w(system, b") (complex-imag ")?;
                        self.w(system, lb.get())?;
                        return self.w(system, b")) false))");
                    }
                    self.w(system, b")) true (ne (complex-imag ")?;
                    self.w(system, la.get())?;
                    self.w(system, b") (complex-imag ")?;
                    self.w(system, lb.get())?;
                    return self.w(system, b"))))");
                }
                self.w(system, b"(")?;
                self.w(system, w)?;
                self.w(system, b" ")?;
                self.value(system, nodes, a, t)?;
                self.w(system, b" ")?;
                self.value(system, nodes, b, t)?;
                return self.w(system, b")");
            }
        }
        let t = self.type_of(system, nodes, index)?;
        let t = self.decay(t)?;
        if t == BOOL {
            return self.emit(system, nodes, index);
        }
        if !self.types.is_scalar(t) {
            return Err(self.uncovered(&[b"a condition that is not a scalar"]));
        }
        if self.types.get(t).kind == Kind::Complex {
            let inner = self.types.get(t).inner;
            let lz = self.tag(b"cx", b"");
            self.w(system, b"(let [")?;
            self.w(system, lz.get())?;
            self.w(system, b" ")?;
            self.emit(system, nodes, index)?;
            self.w(system, b"] (if (ne (complex-real ")?;
            self.w(system, lz.get())?;
            self.w(system, b") ")?;
            self.zero(system, inner)?;
            self.w(system, b") true (ne (complex-imag ")?;
            self.w(system, lz.get())?;
            self.w(system, b") ")?;
            self.zero(system, inner)?;
            return self.w(system, b")))");
        }
        self.w(system, b"(ne ")?;
        let t = if self.types.is_enumeration(t) {
            let p = self.promote(t);
            self.value(system, nodes, index, p)?;
            p
        } else {
            self.emit(system, nodes, index)?;
            t
        };
        self.w(system, b" ")?;
        self.zero(system, t)?;
        self.w(system, b")")
    }

    fn const_null_addr_offset(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u32,
    ) -> Result<Option<(i128, u32)>, Fault> {
        if index == NO_NODE || depth > 16 {
            return Ok(None);
        }
        if is_head(system, nodes, index, b"deref")? {
            let p = child(system, nodes, index, 1)?;
            let pt = self.type_of(system, nodes, p)?;
            let pe = self.types.get(pt);
            if pe.kind == Kind::Pointer
                && let Some(v) = self.constant_value(system, nodes, p)?
            {
                return Ok(Some((v, pe.inner)));
            }
            return Ok(None);
        }
        if is_head(system, nodes, index, b"field")? {
            let base = child(system, nodes, index, 1)?;
            let fname_node = next(system, nodes, base)?;
            if let Some((base_addr, base_ty)) =
                self.const_null_addr_offset(system, nodes, base, depth + 1)?
                && let Some(fname) = symbol(system, nodes, fname_node)?
                && let Some((fty, foff)) = self.field_offset(system, base_ty, &fname, 0)?
            {
                return Ok(Some((base_addr.wrapping_add(foff as i128), fty)));
            }
            return Ok(None);
        }
        if is_head(system, nodes, index, b"index")? {
            let base = child(system, nodes, index, 1)?;
            let idx_node = next(system, nodes, base)?;
            if let Some(iv) = self.constant_value(system, nodes, idx_node)?
                && let Some((base_addr, base_ty)) =
                    self.const_null_addr_offset(system, nodes, base, depth + 1)?
            {
                let be = self.types.get(base_ty);
                if be.kind == Kind::Array {
                    let esz = self.types.get(be.inner).size as i128;
                    if esz > 0 {
                        return Ok(Some((
                            base_addr.wrapping_add(iv.wrapping_mul(esz)),
                            be.inner,
                        )));
                    }
                }
            }
            return Ok(None);
        }
        Ok(None)
    }

    fn constant(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        init: u32,
        ty: u32,
    ) -> Result<(), Fault> {
        if self.cpp
            && self.types.is_integer(ty)
            && let Some(v) = self.constant_value(system, nodes, init)?
        {
            return self.literal(system, ty, v);
        }
        if !self.pure(system, nodes, init)? {
            if self.cpp && self.in_constexpr_global {
                return self.zero(system, ty);
            }
            return Err(self.uncovered(&[b"a static initializer that is not constant"]));
        }
        let from = self.type_of(system, nodes, init)?;
        let fk = self.types.get(from).kind;
        if self.types.is_arithmetic(from)
            && fk != Kind::Float
            && fk != Kind::Complex
            && fk != Kind::Imaginary
        {
            match self.constant_value(system, nodes, init)? {
                Some(v) if self.cpp => return self.literal(system, ty, v),
                Some(_) => {}
                None => {
                    if !is_head(system, nodes, init, b"cast")?
                        && !is_head(system, nodes, init, b"add")?
                        && !is_head(system, nodes, init, b"sub")?
                    {
                        if self.cpp && self.in_constexpr_global {
                            return self.zero(system, ty);
                        }
                        return Err(self.uncovered(&[b"a static initializer that is not constant"]));
                    }
                }
            }
        }
        if self.cpp
            && self.in_constexpr_global
            && (fk == Kind::Record || fk == Kind::Union || fk == Kind::Array)
            && get(system, nodes, init)?.kind == Atom::Symbol
        {
            return self.zero(system, ty);
        }
        self.value(system, nodes, init, ty)
    }

    fn declaration(&mut self, system: &mut System, name: &Name, ft: u32) -> Result<(), Fault> {
        self.deferred += 1;
        let r = self.declaration_now(system, name, ft);
        self.deferred -= 1;
        r
    }

    pub(crate) fn declaration_now(
        &mut self,
        system: &mut System,
        name: &Name,
        ft: u32,
    ) -> Result<(), Fault> {
        let e = self.types.get(ft);
        self.w(system, b"(declare ")?;
        let cap = cap_name(name);
        self.w(system, cap.get())?;
        let is_callback = match self.call_attributes_of(name.get()) {
            Some(c) => super::emit::has_bytes(c, b":callback "),
            None => false,
        };
        if e.variadic || is_callback {
            self.w(system, b" {")?;
            let mut first_attr = true;
            if e.variadic {
                self.w(system, b":variadic true")?;
                first_attr = false;
            }
            if is_callback {
                if !first_attr {
                    self.w(system, b", ")?;
                }
                self.w(system, b":callback true")?;
            }
            self.w(system, b"}")?;
        }
        self.w(system, b" [")?;
        let mut i = 0;
        while i < e.count {
            if i > 0 {
                self.w(system, b", ")?;
            }
            self.w(system, b"p")?;
            self.number(system, i as i128)?;
            self.w(system, b" ")?;
            let pt = self.types.param(ft, i);
            self.spell(system, pt)?;
            let kept = self.cpp_kept_attributes(name, i as usize + 1);
            self.w(system, kept)?;
            i += 1;
        }
        self.w(system, b"] ")?;
        self.spell(system, e.inner)?;
        self.w(system, b")\n")
    }

    fn direct(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        f: u32,
    ) -> Result<Option<Name>, Fault> {
        if self.cpp && is_head(system, nodes, f, b"overload")? {
            return Ok(Some(self.overload(system, nodes, f)?));
        }
        match symbol(system, nodes, f)? {
            Some(s) if self.local(&s).is_none() => match self.decls.find(system, &s)? {
                Some(e) if e.meaning != Meaning::Function => Ok(None),
                _ => Ok(Some(s)),
            },
            _ => Ok(None),
        }
    }

    fn effect_node(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => {
                self.type_of(system, nodes, index)?;
                return self.w(system, b"(begin)");
            }
        };
        let w = h.get();
        let a = child(system, nodes, index, 1)?;
        let b = next(system, nodes, a)?;
        if self.form_meta(system, nodes, index, false)? {
            return Ok(());
        }
        match w {
            b"set!" => self.store(system, nodes, a, b, NO_NODE, b""),
            b"set-op!" => {
                let op = match symbol(system, nodes, a)? {
                    Some(s) => s,
                    None => return Err(self.uncovered(&[b"this compound assignment"])),
                };
                let c = next(system, nodes, b)?;
                self.store(system, nodes, b, c, NO_NODE, op.get())
            }
            b"pre-inc" | b"post-inc" => self.store(system, nodes, a, NO_NODE, a, b"add"),
            b"pre-dec" | b"post-dec" => self.store(system, nodes, a, NO_NODE, a, b"sub"),
            b"call" => self.call(system, nodes, index),
            b"cast" => self.effect(system, nodes, b),
            b"begin" => {
                if self.is_statement(system, nodes, index)? {
                    return self.statement_expression(system, nodes, index, VOID);
                }
                self.w(system, b"(begin")?;
                let mut c = a;
                while c != NO_NODE {
                    self.w(system, b" ")?;
                    self.effect(system, nodes, c)?;
                    c = next(system, nodes, c)?;
                }
                self.w(system, b")")
            }
            b"if" => {
                let c = next(system, nodes, b)?;
                if let Some(cv) = self.constant_value(system, nodes, a)? {
                    return self.effect(system, nodes, if cv != 0 { b } else { c });
                }
                self.w(system, b"(if ")?;
                self.condition(system, nodes, a)?;
                self.w(system, b" ")?;
                self.effect(system, nodes, b)?;
                self.w(system, b" ")?;
                self.effect(system, nodes, c)?;
                self.w(system, b")")
            }
            b"and-then" | b"or-else" => {
                if let Some(cv) = self.constant_value(system, nodes, a)? {
                    if w == b"and-then" {
                        if cv == 0 {
                            return self.w(system, b"(begin)");
                        }
                        return self.effect(system, nodes, b);
                    }
                    if cv != 0 {
                        return self.w(system, b"(begin)");
                    }
                    return self.effect(system, nodes, b);
                }
                self.w(system, b"(if ")?;
                self.condition(system, nodes, a)?;
                if w == b"and-then" {
                    self.w(system, b" ")?;
                    self.effect(system, nodes, b)?;
                    self.w(system, b")")
                } else {
                    self.w(system, b" (begin) ")?;
                    self.effect(system, nodes, b)?;
                    self.w(system, b")")
                }
            }
            _ => {
                if self.pure(system, nodes, index)? {
                    self.type_of(system, nodes, index)?;
                    return self.w(system, b"(begin)");
                }
                self.emit(system, nodes, index)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn element(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        c: u32,
        at: &mut u64,
        designated: &mut bool,
        span: &mut u64,
        sub: &mut u32,
    ) -> Result<u32, Fault> {
        *span = 0;
        *sub = NO_NODE;
        if !is_head(system, nodes, c, b"designate")? {
            return Ok(c);
        }
        *designated = true;
        let d = child(system, nodes, c, 1)?;
        let d0 = first(system, nodes, d)?;
        if !is_head(system, nodes, d0, b"at")? {
            return Err(self.uncovered(&[b"this designator"]));
        }
        let d1 = next(system, nodes, d0)?;
        if d1 != NO_NODE {
            if next(system, nodes, d1)? != NO_NODE {
                return Err(self.uncovered(&[b"this designator"]));
            }
            *sub = d1;
        }
        let k = child(system, nodes, d0, 1)?;
        *at = match self.constant_value(system, nodes, k)? {
            Some(x) if x >= 0 => x as u64,
            _ => return Err(self.uncovered(&[b"a designator that is not constant"])),
        };
        let hi = next(system, nodes, k)?;
        if hi != NO_NODE {
            let h = match self.constant_value(system, nodes, hi)? {
                Some(x) if x >= *at as i128 => x as u64,
                _ => {
                    return Err(
                        self.uncovered(&[b"a designator range that is not constant or is empty"])
                    );
                }
            };
            *span = h - *at;
        }
        child(system, nodes, c, 2)
    }

    fn emit_addr_of(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        if is_head(system, nodes, index, b"if")? {
            let cond = child(system, nodes, index, 1)?;
            let then = next(system, nodes, cond)?;
            let els = next(system, nodes, then)?;
            if els != NO_NODE {
                if let Some(cv) = self.constant_value(system, nodes, cond)? {
                    return self.emit_addr_of(system, nodes, if cv != 0 { then } else { els });
                }
                self.w(system, b"(if ")?;
                self.condition(system, nodes, cond)?;
                self.w(system, b" ")?;
                self.emit_addr_of(system, nodes, then)?;
                self.w(system, b" ")?;
                self.emit_addr_of(system, nodes, els)?;
                return self.w(system, b")");
            }
        }
        if is_head(system, nodes, index, b"deref")? && !self.cpp_owned(system, nodes, index)? {
            let p = child(system, nodes, index, 1)?;
            return self.emit(system, nodes, p);
        }
        if let Some((addr, elem_ty)) = self.const_null_addr_offset(system, nodes, index, 0)? {
            let ptr_ty = self.types.pointer(elem_ty)?;
            return self.literal(system, ptr_ty, addr);
        }
        self.w(system, b"(addr-of ")?;
        self.place(system, nodes, index)?;
        self.w(system, b")")
    }

    fn emit_nested_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        items: &[NestedItem],
        ty: u32,
        constant: bool,
        depth: u32,
    ) -> Result<(), Fault> {
        if depth > 16 {
            return Err(self.uncovered(&[b"nested designators"]));
        }
        let t = self.types.get(ty);
        if t.kind == Kind::Array {
            self.w(system, b"(make ")?;
            self.spell(system, ty)?;
            let mut ai = 0u64;
            while ai < t.length {
                self.w(system, b" ")?;
                let mut leaf_val = NO_NODE;
                let mut sub = [NestedItem::empty(); 32];
                let mut scount = 0usize;
                let mut k = 0usize;
                while k < items.len() {
                    let it = items[k];
                    if it.dnode == NO_NODE {
                        if (it.path_pos as usize) < (it.path_len as usize)
                            && (it.path[it.path_pos as usize] as u64) == ai
                        {
                            if it.path_pos + 1 == it.path_len {
                                leaf_val = it.val;
                                scount = 0;
                            } else if scount < sub.len() {
                                leaf_val = NO_NODE;
                                sub[scount] = it.step();
                                scount += 1;
                            }
                        }
                    } else if is_head(system, nodes, it.dnode, b"at")? {
                        let idx_node = child(system, nodes, it.dnode, 1)?;
                        let lo = match self.constant_value(system, nodes, idx_node)? {
                            Some(x) if x >= 0 => x as u64,
                            _ => {
                                return Err(self.uncovered(&[b"a designator that is not constant"]));
                            }
                        };
                        let hi_node = next(system, nodes, idx_node)?;
                        let hi = if hi_node != NO_NODE {
                            match self.constant_value(system, nodes, hi_node)? {
                                Some(x) if x >= lo as i128 => x as u64,
                                _ => {
                                    return Err(
                                        self.uncovered(&[b"a designator that is not constant"])
                                    );
                                }
                            }
                        } else {
                            lo
                        };
                        if ai >= lo && ai <= hi {
                            let nd = next(system, nodes, it.dnode)?;
                            if nd == NO_NODE {
                                leaf_val = it.val;
                                scount = 0;
                            } else if scount < sub.len() {
                                leaf_val = NO_NODE;
                                sub[scount] = NestedItem::desig(nd, it.val);
                                scount += 1;
                            }
                        }
                    }
                    k += 1;
                }
                if scount > 0 {
                    self.emit_nested_value(
                        system,
                        nodes,
                        &sub[..scount],
                        t.inner,
                        constant,
                        depth + 1,
                    )?;
                } else if leaf_val != NO_NODE {
                    self.initializer(system, nodes, leaf_val, t.inner, constant)?;
                } else {
                    self.zero(system, t.inner)?;
                }
                ai += 1;
            }
            return self.w(system, b")");
        }
        self.w(system, b"(make ")?;
        self.spell(system, ty)?;
        self.w(system, b" {")?;
        let mut done = [false; 32];
        let mut idx = 0usize;
        let mut sub_written = 0usize;
        while idx < items.len() {
            if done[idx] {
                idx += 1;
                continue;
            }
            let it = items[idx];
            let (pos, field, is_leaf) = if it.dnode == NO_NODE {
                let p = it.path[it.path_pos as usize];
                let f = match self.decls.nth_field(system, ty, p)? {
                    Some(f) => f,
                    None => return Err(self.uncovered(&[b"more initializers than fields"])),
                };
                (p, f, it.path_pos + 1 == it.path_len)
            } else {
                let sym = match symbol(system, nodes, it.dnode)? {
                    Some(s) => s,
                    None => return Err(self.uncovered(&[b"nested designators"])),
                };
                let fname = match Name::from(&sym.get()[1..]) {
                    Some(n) => n,
                    None => return Err(self.uncovered(&[b"this designator"])),
                };
                let (p, f, direct) = match self.find_field_step(system, ty, &fname)? {
                    Some(step) => step,
                    None => {
                        return Err(self.uncovered(&[
                            b"field `",
                            fname.get(),
                            b"` of a type without it",
                        ]));
                    }
                };
                (p, f, direct && next(system, nodes, it.dnode)? == NO_NODE)
            };
            if sub_written > 0 {
                self.w(system, b", ")?;
            }
            if is_leaf {
                self.w(system, b":")?;
                self.w(system, field.name.get())?;
                self.w(system, b" ")?;
                self.initializer(system, nodes, it.val, field.ty, constant)?;
                done[idx] = true;
            } else {
                let mut sub = [NestedItem::empty(); 32];
                let mut scount = 0usize;
                let mut k = idx;
                while k < items.len() {
                    if !done[k] {
                        let sit = items[k];
                        if sit.dnode == NO_NODE {
                            if (sit.path_pos as usize) < (sit.path_len as usize)
                                && sit.path[sit.path_pos as usize] == pos
                                && sit.path_pos + 1 < sit.path_len
                            {
                                if scount >= sub.len() {
                                    return Err(self
                                        .uncovered(&[b"more than 32 grouped nested designators"]));
                                }
                                sub[scount] = sit.step();
                                scount += 1;
                                done[k] = true;
                            }
                        } else if let Some(ssym) = symbol(system, nodes, sit.dnode)?
                            && let Some(sfname) = Name::from(&ssym.get()[1..])
                            && let Some((spos, _, sdirect)) =
                                self.find_field_step(system, ty, &sfname)?
                            && spos == pos
                        {
                            let next_d = if sdirect {
                                next(system, nodes, sit.dnode)?
                            } else {
                                sit.dnode
                            };
                            if next_d != NO_NODE {
                                if scount >= sub.len() {
                                    return Err(self
                                        .uncovered(&[b"more than 32 grouped nested designators"]));
                                }
                                sub[scount] = NestedItem::desig(next_d, sit.val);
                                scount += 1;
                                done[k] = true;
                            }
                        }
                    }
                    k += 1;
                }
                self.w(system, b":")?;
                self.w(system, field.name.get())?;
                self.w(system, b" ")?;
                self.emit_nested_value(
                    system,
                    nodes,
                    &sub[..scount],
                    field.ty,
                    constant,
                    depth + 1,
                )?;
            }
            sub_written += 1;
            idx += 1;
        }
        self.w(system, b"})")
    }

    fn emit_node(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        if self.is_later(index) {
            let a = child(system, nodes, index, 1)?;
            return self.place(system, nodes, a);
        }
        if self.form_meta(system, nodes, index, true)? {
            return Ok(());
        }
        match self.volatile_place(system, nodes, index)? {
            0 => {}
            1 => {
                self.w(system, b"(deref ")?;
                self.place(system, nodes, index)?;
                return self.w(system, b")");
            }
            ATOMIC_PLACE => {
                self.plain_atomic(system)?;
                self.w(system, b"(deref ")?;
                self.place(system, nodes, index)?;
                return self.w(system, b")");
            }
            _ => {
                self.w(system, b"(deref (deref ")?;
                self.volatile_view(system, nodes, index)?;
                return self.w(system, b"))");
            }
        }
        let t = self.type_of(system, nodes, index)?;
        let e = self.types.get(t);
        if e.kind == Kind::Array || e.kind == Kind::Vla || e.kind == Kind::Fam {
            self.w(system, b"(addr-of (index ")?;
            self.place(system, nodes, index)?;
            return self.w(system, b" 0))");
        }
        if e.kind == Kind::Function {
            if is_head(system, nodes, index, b"deref")? {
                let p = child(system, nodes, index, 1)?;
                return self.emit(system, nodes, p);
            }
            if is_head(system, nodes, index, b"generic")? {
                let chosen = self.select(system, nodes, index)?;
                return self.emit(system, nodes, chosen);
            }
            if is_head(system, nodes, index, b"if")? {
                let a = child(system, nodes, index, 1)?;
                let b = next(system, nodes, a)?;
                let c = next(system, nodes, b)?;
                if let Some(cv) = self.constant_value(system, nodes, a)? {
                    return self.emit(system, nodes, if cv != 0 { b } else { c });
                }
                self.w(system, b"(if ")?;
                self.condition(system, nodes, a)?;
                self.w(system, b" ")?;
                self.emit(system, nodes, b)?;
                self.w(system, b" ")?;
                self.emit(system, nodes, c)?;
                return self.w(system, b")");
            }
            let s = match symbol(system, nodes, index)? {
                Some(s) => s,
                None => return Err(self.uncovered(&[b"this function value"])),
            };
            if self.local(&s).is_some() {
                return self.place(system, nodes, index);
            }
            let cap = self.callee_name(system, &s)?;
            self.w(system, cap.get())?;
            return self.mention(system, &s, t);
        }
        if self.types.is_integer(t)
            && e.kind == Kind::Int
            && !self.is_layout(system, nodes, index)?
            && let Some(v) = self.constant_value(system, nodes, index)?
        {
            return self.literal(system, t, v);
        }
        let n = get(system, nodes, index)?;
        if n.kind == Atom::Symbol {
            if let Some(s) = symbol(system, nodes, index)?
                && self.local(&s).is_none()
                && let Some(reg) = self.global_reg(&s)
            {
                let tmp = self.tag(b"reg", b"");
                let is_cap_reg = !self.types.target.cheriot
                    && self.types.target.pointer > self.types.target.long
                    && (self.types.is_pointer(t) || self.types.get(t).intcap);
                if is_cap_reg {
                    self.w(system, b"(let [^:mut ")?;
                    self.w(system, tmp.get())?;
                    self.w(system, b" (the ")?;
                    self.spell(system, t)?;
                    self.w(
                        system,
                        if self.types.is_pointer(t) {
                            b" nil)] (asm {:volatile true} [(out \"=C\" "
                        } else {
                            b" 0)] (asm {:volatile true} [(out \"=C\" "
                        },
                    )?;
                    self.w(system, tmp.get())?;
                    self.w(system, b")] \"ymv %0, ")?;
                    let r = reg.get();
                    let r = if r.len() > 1 && r[0] == b'c' {
                        &r[1..]
                    } else {
                        r
                    };
                    self.w(system, r)?;
                    self.w(system, b"\") ")?;
                    self.w(system, tmp.get())?;
                    return self.w(system, b")");
                }
                self.w(system, b"(let [^:mut ")?;
                self.w(system, tmp.get())?;
                self.w(
                    system,
                    b" (the usize 0)] (asm {:volatile true} [(out \"=r\" ",
                )?;
                self.w(system, tmp.get())?;
                self.w(system, b")] \"mv %0, ")?;
                self.w(system, reg.get())?;
                self.w(system, b"\") (cast ")?;
                self.spell(system, t)?;
                self.w(system, b" ")?;
                self.w(system, tmp.get())?;
                return self.w(system, b"))");
            }
            return self.place(system, nodes, index);
        }
        if n.kind == Atom::Boolean {
            return self.literal(system, t, if n.value != 0 { 1 } else { 0 });
        }
        if n.kind == Atom::Text || n.kind == Atom::Bytes {
            return self.place(system, nodes, index);
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Err(self.uncovered(&[b"an expression that is not a list"])),
        };
        let a = child(system, nodes, index, 1)?;
        let b = next(system, nodes, a)?;
        let w = h.get();
        if comparison(w) || logical(w) {
            self.w(system, b"(if ")?;
            self.condition(system, nodes, index)?;
            self.w(system, b" (the i32 1) (the i32 0))")?;
            return Ok(());
        }
        match w {
            b"wide" | b"utf16" | b"utf32" => self.place(system, nodes, index),
            b"the" => {
                let n = get(system, nodes, b)?;
                if n.kind == Atom::Decimal {
                    self.w(system, b"(the ")?;
                    self.spell(system, t)?;
                    self.w(system, b" ")?;
                    self.raw(system, nodes, b)?;
                    return self.w(system, b")");
                }
                if let Some(h) = head(system, nodes, b)? {
                    if h.is(b"hex") {
                        let s = child(system, nodes, b, 1)?;
                        let mut raw = [0u8; 128];
                        if let Some(len) = bytes(system, nodes, s, &mut raw)? {
                            let mut dec = Text::new();
                            if decode_hex_float(&raw[..len], &mut dec) {
                                self.w(system, b"(the ")?;
                                self.spell(system, t)?;
                                self.w(system, b" ")?;
                                self.w(system, dec.get())?;
                                return self.w(system, b")");
                            }
                        }
                    }
                    return Err(self.construct(h.get()));
                }
                Err(self.uncovered(&[b"this literal"]))
            }
            b"add" | b"sub" => {
                if self.types.is_pointer(t) || t == ISIZE {
                    let x = self.type_of(system, nodes, a)?;
                    let x = self.decay(x)?;
                    if self.types.is_pointer(x) {
                        return self.pointer_arithmetic(system, nodes, w == b"sub", a, b, t);
                    }
                    let y = self.type_of(system, nodes, b)?;
                    let y = self.decay(y)?;
                    if self.types.is_pointer(y) {
                        return self.pointer_arithmetic(system, nodes, false, b, a, t);
                    }
                }
                self.arithmetic(system, nodes, w, a, b, t)
            }
            b"mul" | b"div" | b"rem" | b"and" | b"or" | b"xor" => {
                self.arithmetic(system, nodes, w, a, b, t)
            }
            b"shl" if self.flags.wrapv => {
                self.w(system, b"(shl.mask ")?;
                self.value(system, nodes, a, t)?;
                self.w(system, b" ")?;
                self.value(system, nodes, b, t)?;
                self.w(system, b")")
            }
            b"shl" if !e.signed => {
                let shift = self.unsigned_shl_start(system, nodes, b, t)?;
                self.value(system, nodes, a, t)?;
                self.unsigned_shl_end(system, nodes, b, t, &shift)
            }
            b"shl" | b"shr" => {
                let op: &[u8] = if w == b"shl" {
                    b"(shl.trap "
                } else if e.signed {
                    b"(sar.trap "
                } else {
                    b"(shr.trap "
                };
                self.w(system, op)?;
                self.value(system, nodes, a, t)?;
                self.w(system, b" ")?;
                self.value(system, nodes, b, t)?;
                self.w(system, b")")
            }
            b"neg" => {
                if e.kind == Kind::Complex {
                    self.w(system, b"(complex-sub ")?;
                    self.zero(system, t)?;
                    self.w(system, b" ")?;
                    self.value(system, nodes, a, t)?;
                    return self.w(system, b")");
                }
                if e.kind == Kind::Float {
                    self.w(system, b"(mul.wrap ")?;
                    self.value(system, nodes, a, t)?;
                    self.w(system, b" (the ")?;
                    self.spell(system, t)?;
                    return self.w(system, b" -1.0))");
                }
                self.w(system, b"(")?;
                let op = self.operator(b"sub", t);
                self.w(system, op.get())?;
                self.w(system, b" ")?;
                self.zero(system, t)?;
                self.w(system, b" ")?;
                self.value(system, nodes, a, t)?;
                self.w(system, b")")
            }
            b"pos" => self.value(system, nodes, a, t),
            b"not" => {
                if e.kind == Kind::Complex {
                    self.w(system, b"(complex-conj ")?;
                    self.value(system, nodes, a, t)?;
                    return self.w(system, b")");
                }
                self.w(system, b"(not ")?;
                self.value(system, nodes, a, t)?;
                self.w(system, b")")
            }
            b"complex-real" => {
                let x = self.type_of(system, nodes, a)?;
                let xe = self.types.get(x);
                if xe.kind == Kind::Complex {
                    self.w(system, b"(complex-real ")?;
                    self.emit(system, nodes, a)?;
                    self.w(system, b")")
                } else if xe.kind == Kind::Imaginary {
                    self.zero(system, t)
                } else {
                    self.emit(system, nodes, a)
                }
            }
            b"complex-imag" => {
                let x = self.type_of(system, nodes, a)?;
                let xe = self.types.get(x);
                if xe.kind == Kind::Complex {
                    self.w(system, b"(complex-imag ")?;
                    self.emit(system, nodes, a)?;
                    self.w(system, b")")
                } else if xe.kind == Kind::Imaginary {
                    self.emit(system, nodes, a)
                } else {
                    self.zero(system, t)
                }
            }
            b"complex-make" => {
                let inner = self.types.get(t).inner;
                self.w(system, b"(complex-make ")?;
                self.value(system, nodes, a, inner)?;
                self.w(system, b" ")?;
                self.value(system, nodes, b, inner)?;
                self.w(system, b")")
            }
            b"va-arg" => {
                self.w(system, b"(va-arg ")?;
                self.spell(system, t)?;
                self.w(system, b" ")?;
                self.place(system, nodes, a)?;
                self.w(system, b")")
            }
            b"deref" | b"index" | b"member-access" => self.place(system, nodes, index),
            b"field" => {
                if !self.cpp_is_place(system, nodes, a)? {
                    let x = self.type_of(system, nodes, a)?;
                    let mut path = [Name::new(); 12];
                    let plen = if let Some(f) = symbol(system, nodes, b)? {
                        match self.resolve_field_path(system, x, &f, &mut path, 0)? {
                            Some((_, n)) => n,
                            None => 0,
                        }
                    } else {
                        0
                    };
                    let rv = self.tag(b"__cap_rv", b"");
                    self.w(system, b"(let [")?;
                    self.w(system, rv.get())?;
                    self.w(system, b" ")?;
                    self.emit(system, nodes, a)?;
                    self.w(system, b"] ")?;
                    let mut i = 0;
                    while i <= plen {
                        self.w(system, b"(field ")?;
                        i += 1;
                    }
                    self.w(system, rv.get())?;
                    i = 0;
                    while i < plen {
                        self.w(system, b" ")?;
                        self.w(system, path[i].get())?;
                        self.w(system, b")")?;
                        i += 1;
                    }
                    self.w(system, b" ")?;
                    self.raw(system, nodes, b)?;
                    return self.w(system, b"))");
                }
                self.place(system, nodes, index)
            }
            b"addr-of" => {
                if let Some((rec_ty, fld_name, _)) = self.member_ptr_target(system, nodes, a)? {
                    self.w(system, b"(cast ")?;
                    self.spell(system, t)?;
                    self.w(system, b" (offsetof ")?;
                    self.spell(system, rec_ty)?;
                    self.w(system, b" ")?;
                    self.w(system, fld_name.get())?;
                    return self.w(system, b"))");
                }
                if is_head(system, nodes, a, b"deref")? && !self.cpp_owned(system, nodes, a)? {
                    let p = child(system, nodes, a, 1)?;
                    return self.emit(system, nodes, p);
                }
                let x = self.type_of(system, nodes, a)?;
                if self.types.get(x).kind == Kind::Function {
                    return self.emit(system, nodes, a);
                }
                self.emit_addr_of(system, nodes, a)
            }
            b"call" => self.call(system, nodes, index),
            b"set!" | b"set-op!" | b"pre-inc" | b"pre-dec" | b"post-inc" | b"post-dec" => {
                self.assignment_value(system, nodes, index, w)
            }
            b"if" => {
                let c = next(system, nodes, b)?;
                if let Some(cv) = self.constant_value(system, nodes, a)? {
                    return self.value(system, nodes, if cv != 0 { b } else { c }, t);
                }
                let ub = self.unwrap_const_if(system, nodes, b)?;
                let uc = self.unwrap_const_if(system, nodes, c)?;
                if self.pure(system, nodes, a)? && self.same_pure_target(system, nodes, ub, uc)? {
                    return self.value(system, nodes, ub, t);
                }
                self.w(system, b"(if ")?;
                self.condition(system, nodes, a)?;
                self.w(system, b" ")?;
                self.value(system, nodes, b, t)?;
                self.w(system, b" ")?;
                self.value(system, nodes, c, t)?;
                self.w(system, b")")
            }
            b"begin" => {
                if self.is_statement(system, nodes, index)? {
                    return self.statement_expression(system, nodes, index, t);
                }
                self.w(system, b"(begin")?;
                let mut c = a;
                while c != NO_NODE {
                    let after = next(system, nodes, c)?;
                    self.w(system, b" ")?;
                    if after == NO_NODE {
                        self.emit(system, nodes, c)?;
                    } else {
                        self.effect(system, nodes, c)?;
                    }
                    c = after;
                }
                self.w(system, b")")
            }
            b"cast" => {
                if crate::typing::statements::is_auto_shape(system, nodes, a)? {
                    return self.emit(system, nodes, b);
                }
                if t == VOID {
                    return self.effect(system, nodes, b);
                }
                let te = self.types.get(t);
                if self.cpp
                    && te.kind == Kind::Pointer
                    && (te.owner == crate::typing::cpp::READ
                        || te.owner == crate::typing::cpp::WRITE)
                    && self.cpp_is_place(system, nodes, b)?
                {
                    let pt = self.type_of_place(system, nodes, b)?;
                    let need_cast = pt != te.inner;
                    if need_cast {
                        self.w(system, b"(cast ")?;
                        self.spell(system, t)?;
                        self.w(system, b" ")?;
                    }
                    let bw: &[u8] = if te.owner == crate::typing::cpp::WRITE {
                        b"(borrow-mut "
                    } else {
                        b"(borrow "
                    };
                    self.w(system, bw)?;
                    self.place(system, nodes, b)?;
                    self.w(system, b")")?;
                    if need_cast {
                        self.w(system, b")")?;
                    }
                    return Ok(());
                }
                if self.cpp_cast_const(system, nodes, a, b, t)? {
                    return Ok(());
                }
                self.value(system, nodes, b, t)
            }
            b"label-address" => {
                self.w(system, b"(label-address ")?;
                if let Some(s) = symbol(system, nodes, a)? {
                    let resolved = self.resolve_label(&s);
                    self.w(system, resolved.get())?;
                } else {
                    self.raw(system, nodes, a)?;
                }
                self.w(system, b")")
            }
            b"elvis" => self.elvis(system, nodes, index, t),
            b"generic" => {
                let s = self.select(system, nodes, index)?;
                self.emit(system, nodes, s)
            }
            b"compound-literal" => self.compound(system, nodes, index, t),
            b"offsetof" => {
                let x = self.ctype(system, nodes, a)?;
                let direct = match symbol(system, nodes, b)? {
                    Some(f) if next(system, nodes, b)? == NO_NODE => {
                        self.decls.field(system, x, &f)?.is_some()
                    }
                    _ => false,
                };
                if !direct {
                    if let Some(v) = self.constant_value(system, nodes, index)? {
                        return self.literal(system, t, v);
                    }
                    let mut cur_t = x;
                    let mut const_off: i128 = 0;
                    let mut terms = [(NO_NODE, 0u64); 8];
                    let mut nterms = 0usize;
                    let mut ok = true;
                    let mut d = b;
                    while d != NO_NODE {
                        if let Some(f) = symbol(system, nodes, d)? {
                            match self.field_offset(system, cur_t, &f, 0)? {
                                Some((fty, foff)) => {
                                    const_off += foff as i128;
                                    cur_t = fty;
                                }
                                None => {
                                    ok = false;
                                    break;
                                }
                            }
                        } else if is_head(system, nodes, d, b"at")? {
                            let ce = self.types.get(cur_t);
                            if ce.kind != Kind::Array && ce.kind != Kind::Fam {
                                ok = false;
                                break;
                            }
                            let inner = ce.inner;
                            let esize = self.types.get(inner).size;
                            let idx_expr = child(system, nodes, d, 1)?;
                            if let Some(ci) = self.constant_value(system, nodes, idx_expr)? {
                                const_off += ci * esize as i128;
                            } else if nterms < terms.len() {
                                terms[nterms] = (idx_expr, esize);
                                nterms += 1;
                            } else {
                                ok = false;
                                break;
                            }
                            cur_t = inner;
                        } else {
                            ok = false;
                            break;
                        }
                        d = next(system, nodes, d)?;
                    }
                    if ok && nterms > 0 {
                        let mut ti = 0usize;
                        while ti < nterms {
                            self.w(system, b"(add.wrap ")?;
                            ti += 1;
                        }
                        self.literal(system, t, const_off)?;
                        ti = 0;
                        while ti < nterms {
                            let (expr, esize) = terms[ti];
                            self.w(system, b" (mul.wrap ")?;
                            self.value(system, nodes, expr, t)?;
                            self.w(system, b" ")?;
                            self.literal(system, t, esize as i128)?;
                            self.w(system, b"))")?;
                            ti += 1;
                        }
                        return Ok(());
                    }
                    return Err(
                        self.uncovered(&[b"`offsetof` of a member that is not a field name"])
                    );
                }
                self.w(system, b"(offsetof ")?;
                self.spell(system, x)?;
                self.w(system, b" ")?;
                self.raw(system, nodes, b)?;
                self.w(system, b")")
            }
            b"sizeof" | b"alignof" => {
                let x = match self.type_or_expression(system, nodes, a)? {
                    Some(x) => x,
                    None => return Err(self.uncovered(&[b"this `sizeof`"])),
                };
                let xe = self.types.get(x);
                if !xe.complete {
                    return Err(self.uncovered(&[b"`sizeof` of an incomplete type"]));
                }
                if w == b"sizeof" && xe.kind == Kind::Vla {
                    if is_head(system, nodes, a, b"typeof")? {
                        let expr = child(system, nodes, a, 1)?;
                        self.w(system, b"(sizeof-val ")?;
                        self.place(system, nodes, expr)?;
                        return self.w(system, b")");
                    }
                    if !self.is_type(system, nodes, a)? {
                        self.w(system, b"(sizeof-val ")?;
                        self.place(system, nodes, a)?;
                        return self.w(system, b")");
                    }
                    let len_node = vla_type_length(system, nodes, a)?;
                    if len_node != NO_NODE {
                        self.w(system, b"(mul.wrap ")?;
                        self.value(system, nodes, len_node, USIZE)?;
                        self.w(system, b" (sizeof ")?;
                        self.spell(system, xe.inner)?;
                        return self.w(system, b"))");
                    }
                }
                self.w(
                    system,
                    if w == b"sizeof" {
                        b"(sizeof "
                    } else {
                        b"(alignof "
                    },
                )?;
                self.spell(system, x)?;
                self.w(system, b")")
            }
            _ => self.cpp_emit(system, nodes, w, a, t),
        }
    }

    fn emit_optional_conversion(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        from: u32,
        to: u32,
    ) -> Result<bool, Fault> {
        let base_name = match Name::from(b"__base") {
            Some(n) => n,
            None => return Ok(false),
        };
        let engaged_name = match Name::from(b"__engaged_") {
            Some(n) => n,
            None => return Ok(false),
        };
        let val_name = match Name::from(b"__val_") {
            Some(n) => n,
            None => return Ok(false),
        };
        let mut chain = [0u32; 16];
        let mut depth = 0usize;
        let mut cur = to;
        let mut union_fld_name = Name::new();
        let mut union_ty = 0u32;
        let mut val_ty = 0u32;
        let mut engaged_ty = 0u32;
        while depth < 16 {
            chain[depth] = cur;
            depth += 1;
            if let Some(ef) = self.decls.field(system, cur, &engaged_name)?
                && let Some(uf) = self.decls.nth_field(system, cur, 0)?
                && self.types.get(uf.ty).kind == Kind::Union
                && let Some(vf) = self.decls.field(system, uf.ty, &val_name)?
            {
                let want_from = self.types.unqualified(from)?;
                let fentry = self.types.get(want_from);
                let fname = fentry.name.get();
                if fentry.kind == Kind::Record
                    && (fname == b"std.__1.nullopt_t"
                        || fname == b"std.nullopt_t"
                        || fname.ends_with(b".nullopt_t"))
                {
                    self.zero(system, to)?;
                    return Ok(true);
                }
                let want_val = self.types.unqualified(vf.ty)?;
                if want_from == want_val || self.rank(from, vf.ty).is_some() {
                    union_fld_name = uf.name;
                    union_ty = uf.ty;
                    val_ty = vf.ty;
                    engaged_ty = ef.ty;
                    break;
                }
                return Ok(false);
            }
            match self.decls.field(system, cur, &base_name)? {
                Some(bf) => cur = bf.ty,
                None => return Ok(false),
            }
        }
        if union_ty == 0 {
            return Ok(false);
        }
        let mut d = 0usize;
        while d + 1 < depth {
            self.w(system, b"(make ")?;
            self.spell(system, chain[d])?;
            self.w(system, b" {:")?;
            self.w(system, base_name.get())?;
            self.w(system, b" ")?;
            d += 1;
        }
        self.w(system, b"(make ")?;
        self.spell(system, chain[depth - 1])?;
        self.w(system, b" {:")?;
        self.w(system, union_fld_name.get())?;
        self.w(system, b" (make ")?;
        self.spell(system, union_ty)?;
        self.w(system, b" {:")?;
        self.w(system, val_name.get())?;
        self.w(system, b" ")?;
        self.value(system, nodes, index, val_ty)?;
        self.w(system, b"}), :")?;
        self.w(system, engaged_name.get())?;
        self.w(system, b" ")?;
        self.literal(system, engaged_ty, 1)?;
        self.w(system, b"})")?;
        let mut cd = depth - 1;
        while cd > 0 {
            cd -= 1;
            let mut fi = 0u32;
            while let Some(fld) = self.decls.nth_field(system, chain[cd], fi)? {
                if fld.name.get() != base_name.get() {
                    self.w(system, b", :")?;
                    self.w(system, fld.name.get())?;
                    self.w(system, b" ")?;
                    self.zero(system, fld.ty)?;
                }
                fi += 1;
            }
            self.w(system, b"})")?;
        }
        Ok(true)
    }

    fn emit_variant_conversion(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        from: u32,
        to: u32,
    ) -> Result<bool, Fault> {
        let impl_name = match Name::from(b"__impl") {
            Some(n) => n,
            None => return Ok(false),
        };
        let impl_fld = match self.decls.field(system, to, &impl_name)? {
            Some(f) => f,
            None => return Ok(false),
        };
        let base_name = match Name::from(b"__base") {
            Some(n) => n,
            None => return Ok(false),
        };
        let data_name = match Name::from(b"__data") {
            Some(n) => n,
            None => return Ok(false),
        };
        let index_name = match Name::from(b"__index") {
            Some(n) => n,
            None => return Ok(false),
        };
        let mut chain = [0u32; 16];
        let mut depth = 0usize;
        let mut cur = impl_fld.ty;
        let mut data_ty = 0u32;
        let mut index_ty = 0u32;
        while depth < 16 {
            chain[depth] = cur;
            depth += 1;
            if let Some(df) = self.decls.field(system, cur, &data_name)?
                && let Some(ixf) = self.decls.field(system, cur, &index_name)?
            {
                data_ty = df.ty;
                index_ty = ixf.ty;
                break;
            }
            match self.decls.field(system, cur, &base_name)? {
                Some(bf) => cur = bf.ty,
                None => return Ok(false),
            }
        }
        if data_ty == 0 || self.types.get(data_ty).kind != Kind::Union {
            return Ok(false);
        }
        let head_name = match Name::from(b"__head") {
            Some(n) => n,
            None => return Ok(false),
        };
        let tail_name = match Name::from(b"__tail") {
            Some(n) => n,
            None => return Ok(false),
        };
        let value_name = match Name::from(b"__value") {
            Some(n) => n,
            None => return Ok(false),
        };
        let want_from = self.types.unqualified(from)?;
        let mut unions = [0u32; 32];
        let mut udepth = 0usize;
        let mut ucur = data_ty;
        let mut alt_rec = 0u32;
        let mut alt_val_ty = 0u32;
        while udepth < 32 && self.types.get(ucur).kind == Kind::Union {
            unions[udepth] = ucur;
            if let Some(hf) = self.decls.field(system, ucur, &head_name)?
                && let Some(vf) = self.decls.field(system, hf.ty, &value_name)?
                && self.types.unqualified(vf.ty)? == want_from
            {
                alt_rec = hf.ty;
                alt_val_ty = vf.ty;
                break;
            }
            udepth += 1;
            match self.decls.field(system, ucur, &tail_name)? {
                Some(tf) => ucur = tf.ty,
                None => return Ok(false),
            }
        }
        if alt_rec == 0 {
            return Ok(false);
        }
        self.w(system, b"(make ")?;
        self.spell(system, to)?;
        self.w(system, b" {")?;
        let mut fi = 0u32;
        let mut written = 0u32;
        while let Some(fld) = self.decls.nth_field(system, to, fi)? {
            if written > 0 {
                self.w(system, b", ")?;
            }
            self.w(system, b":")?;
            self.w(system, fld.name.get())?;
            self.w(system, b" ")?;
            if fld.name == impl_name {
                let mut ci = 0usize;
                while ci + 1 < depth {
                    self.w(system, b"(make ")?;
                    self.spell(system, chain[ci])?;
                    self.w(system, b" {:__base ")?;
                    ci += 1;
                }
                self.w(system, b"(make ")?;
                self.spell(system, chain[depth - 1])?;
                self.w(system, b" {:__data ")?;
                let mut ui = 0usize;
                while ui < udepth {
                    self.w(system, b"(make ")?;
                    self.spell(system, unions[ui])?;
                    self.w(system, b" {:__tail ")?;
                    ui += 1;
                }
                self.w(system, b"(make ")?;
                self.spell(system, unions[udepth])?;
                self.w(system, b" {:__head (make ")?;
                self.spell(system, alt_rec)?;
                self.w(system, b" {:__value ")?;
                self.value(system, nodes, index, alt_val_ty)?;
                self.w(system, b"})})")?;
                ui = 0;
                while ui < udepth {
                    self.w(system, b"})")?;
                    ui += 1;
                }
                self.w(system, b", :__index ")?;
                self.literal(system, index_ty, udepth as i128)?;
                self.w(system, b"})")?;
                ci = 0;
                while ci + 1 < depth {
                    self.w(system, b"})")?;
                    ci += 1;
                }
            } else {
                self.zero(system, fld.ty)?;
            }
            written += 1;
            fi += 1;
        }
        self.w(system, b"})")?;
        Ok(true)
    }

    fn external(&mut self, system: &mut System, name: &Name, ft: u32) -> Result<(), Fault> {
        let e = self.types.get(ft);
        let contract = contracts::find(name.get());
        self.deferred += 1;
        self.w(system, b"(extern ")?;
        let cap = self.callee_name(system, name)?;
        self.w(system, cap.get())?;
        self.w(system, b" ")?;
        let mut named = false;
        if let Some(c) = &contract
            && c.count == e.count as usize
        {
            let mut copy = [0u8; 1024];
            let n = c.map.length;
            copy[..n].copy_from_slice(c.map.get());
            self.w(system, &copy[..n - 1])?;
            named = true;
        } else {
            self.w(system, b"{:abi :c")?;
        }
        if e.variadic {
            self.w(system, b", :variadic true")?;
        }
        let mut call = [0u8; super::state::CALLEE_ATTRS];
        let mut call_length = 0;
        if let Some(c) = self.call_attributes_of(name.get()) {
            call[..c.len()].copy_from_slice(c);
            call_length = c.len();
        }
        self.w(system, &call[..call_length])?;
        let mut levels = Text::new();
        let mask = self.cpp_consts_of(name, 0);
        if mask != 0 {
            levels.put(b", ");
            crate::typing::cpp::put_const_levels(&mut levels, b":cpp/result-const", mask);
            self.w(system, levels.get())?;
        }
        self.w(system, b"}")?;
        self.w(system, b" [")?;
        let mut i = 0;
        while i < e.count {
            if i > 0 {
                self.w(system, b", ")?;
            }
            if named && let Some(c) = &contract {
                let p = c.params[i as usize];
                self.w(system, p.get())?;
            } else {
                self.w(system, b"p")?;
                self.number(system, i as i128)?;
            }
            self.w(system, b" ")?;
            let pt = self.types.param(ft, i);
            self.spell(system, pt)?;
            let mask = self.cpp_consts_of(name, i as usize + 1);
            let kept = self.cpp_kept_attributes(name, i as usize + 1);
            if mask != 0 || !kept.is_empty() {
                levels.clear();
                levels.put(b" {");
                let mut first = true;
                if mask != 0 {
                    crate::typing::cpp::put_const_levels(&mut levels, b":cpp/const", mask);
                    first = false;
                }
                if kept.len() > 3 {
                    if !first {
                        levels.put(b", ");
                    }
                    levels.put(&kept[2..kept.len() - 1]);
                }
                levels.put(b"}");
                self.w(system, levels.get())?;
            }
            i += 1;
        }
        self.w(system, b"] ")?;
        self.spell(system, e.inner)?;
        self.w(system, b")\n")?;
        self.deferred -= 1;
        Ok(())
    }

    fn find_field_step(
        &mut self,
        system: &mut System,
        ty: u32,
        name: &Name,
    ) -> Result<Option<(u32, crate::typing::declarations::Field, bool)>, Fault> {
        let mut i = 0u32;
        while let Some(f) = self.decls.nth_field(system, ty, i)? {
            if f.name == *name {
                return Ok(Some((i, f, true)));
            }
            i += 1;
        }
        let mut j = 0u32;
        while let Some(sub) = self.decls.nth_field(system, ty, j)? {
            if sub.name.get().starts_with(b"__anon_")
                && self.field_offset(system, sub.ty, name, 0)?.is_some()
            {
                return Ok(Some((j, sub, false)));
            }
            j += 1;
        }
        Ok(None)
    }

    fn find_later(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        statement: u32,
    ) -> Result<(), Fault> {
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(()),
        };
        if h.is(b"and-then") || h.is(b"or-else") || h.is(b"if") {
            return Ok(());
        }
        if (h.is(b"post-inc") || h.is(b"post-dec")) && self.later_count < LATER {
            let a = child(system, nodes, index, 1)?;
            if let Some(s) = symbol(system, nodes, a)?
                && self.local(&s).is_some()
                && self.occurrences(system, nodes, statement, &s)? == 1
                && !self.addressed(system, nodes, self.body, &s)?
            {
                self.later[self.later_count] = index;
                self.later_count += 1;
                return Ok(());
            }
        }
        let mut c = child(system, nodes, index, 1)?;
        while c != NO_NODE {
            self.find_later(system, nodes, c, statement)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    fn form_meta(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        value: bool,
    ) -> Result<bool, Fault> {
        if !is_head(system, nodes, index, b"meta")? {
            return Ok(false);
        }
        let map = child(system, nodes, index, 1)?;
        let f = next(system, nodes, map)?;
        if self.restored(system, nodes, map, f)? {
            return Ok(true);
        }
        self.w(system, b"^")?;
        self.raw(system, nodes, map)?;
        self.w(system, b" ")?;
        if value {
            self.emit(system, nodes, f)?;
        } else {
            self.effect(system, nodes, f)?;
        }
        Ok(true)
    }

    fn has_call(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        if let Some(h) = head(system, nodes, index)? {
            if h.is(b"call") || h.is(b"asm") || self.is_statement(system, nodes, index)? {
                return Ok(true);
            }
            let mut c = child(system, nodes, index, 1)?;
            while c != NO_NODE {
                if self.has_call(system, nodes, c)? {
                    return Ok(true);
                }
                c = next(system, nodes, c)?;
            }
        }
        Ok(false)
    }

    fn initializer_node(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        init: u32,
        ty: u32,
        constant: bool,
    ) -> Result<(), Fault> {
        let t = self.types.get(ty);
        let n = get(system, nodes, init)?;
        if t.kind == Kind::Array && (n.kind == Atom::Text || n.kind == Atom::Bytes) {
            return self.string_initializer(system, nodes, init, ty);
        }
        if t.kind == Kind::Array
            && (is_head(system, nodes, init, b"wide")?
                || is_head(system, nodes, init, b"utf16")?
                || is_head(system, nodes, init, b"utf32")?)
        {
            let s = child(system, nodes, init, 1)?;
            return self.wide_string_initializer(system, nodes, s, ty);
        }
        if !is_vector(system, nodes, init)? {
            if constant
                && self.cpp
                && self.in_constexpr_global
                && !self.pure(system, nodes, init)?
            {
                return self.zero(system, ty);
            }
            if t.kind == Kind::Array || t.kind == Kind::Record || t.kind == Kind::Union {
                let from = self.type_of(system, nodes, init)?;
                if self.types.unqualified(from)? != self.types.unqualified(ty)? {
                    if t.kind == Kind::Record
                        && let Some(fld) = self.decls.nth_field(system, ty, 0)?
                        && self.decls.nth_field(system, ty, 1)?.is_none()
                    {
                        self.w(system, b"(make ")?;
                        self.spell(system, ty)?;
                        self.w(system, b" {:")?;
                        self.w(system, fld.name.get())?;
                        self.w(system, b" ")?;
                        self.initializer(system, nodes, init, fld.ty, constant)?;
                        return self.w(system, b"})");
                    }
                    return Err(self.uncovered(&[b"this initializer"]));
                }
            }
            if constant {
                return self.constant(system, nodes, init, ty);
            }
            return self.value(system, nodes, init, ty);
        }
        match t.kind {
            Kind::Array | Kind::Fam => self.array_initializer(system, nodes, init, ty, constant),
            Kind::Record | Kind::Union => {
                self.record_initializer(system, nodes, init, ty, constant)
            }
            _ => {
                let c = first(system, nodes, init)?;
                if c == NO_NODE {
                    return self.zero(system, ty);
                }
                if next(system, nodes, c)? != NO_NODE {
                    return Err(self.uncovered(&[b"a braced scalar initializer without one value"]));
                }
                self.initializer(system, nodes, c, ty, constant)
            }
        }
    }

    fn is_aggregate(&self, t: u32) -> bool {
        let k = self.types.get(t).kind;
        k == Kind::Array || k == Kind::Record || k == Kind::Union
    }

    fn is_later(&self, index: u32) -> bool {
        let mut i = 0;
        while i < self.later_count {
            if self.later[i] == index {
                return true;
            }
            i += 1;
        }
        false
    }

    fn is_layout(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        if is_head(system, nodes, index, b"cast")? {
            let a = child(system, nodes, index, 1)?;
            let x = next(system, nodes, a)?;
            return self.is_layout(system, nodes, x);
        }
        Ok(is_head(system, nodes, index, b"sizeof")?
            || is_head(system, nodes, index, b"alignof")?
            || is_head(system, nodes, index, b"offsetof")?)
    }

    fn is_null_ptr_const(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        let saved = self.strict_ice;
        self.strict_ice = true;
        let res = if is_head(system, nodes, index, b"cast")? {
            let ty_node = child(system, nodes, index, 1)?;
            let inner = next(system, nodes, ty_node)?;
            let ct = self.ctype(system, nodes, ty_node)?;
            let ce = self.types.get(ct);
            if ce.kind == Kind::Pointer && self.types.get(ce.inner).kind == Kind::Void {
                Ok(self.constant_value(system, nodes, inner)? == Some(0))
            } else {
                Ok(false)
            }
        } else {
            let t = self.type_of(system, nodes, index)?;
            Ok(self.types.is_integer(t) && self.constant_value(system, nodes, index)? == Some(0))
        };
        self.strict_ice = saved;
        res
    }

    fn member_ptr_target(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        a: u32,
    ) -> Result<Option<(u32, Name, u32)>, Fault> {
        if !self.cpp {
            return Ok(None);
        }
        let s = match symbol(system, nodes, a)? {
            Some(s) => s,
            None => return Ok(None),
        };
        if self.local(&s).is_some() || self.decls.find(system, &s)?.is_some() {
            return Ok(None);
        }
        let bytes = s.get();
        let mut dot = bytes.len();
        while dot > 0 {
            dot -= 1;
            if bytes[dot] == b'.' {
                break;
            }
        }
        if dot == 0 || bytes[dot] != b'.' || dot + 1 >= bytes.len() {
            return Ok(None);
        }
        let cls_name = match Name::from(&bytes[..dot]) {
            Some(n) => n,
            None => return Ok(None),
        };
        let fld_name = match Name::from(&bytes[dot + 1..]) {
            Some(n) => n,
            None => return Ok(None),
        };
        let mut rec_ty = self.find_named_record(system, cls_name.get())?;
        if rec_ty.is_none() {
            rec_ty = self.types.find_tagged(Kind::Record, &cls_name);
        }
        if rec_ty.is_none()
            && let Some(e) = self.decls.find(system, &cls_name)?
            && e.meaning == Meaning::Typedef
        {
            let k = self.types.get(e.ty).kind;
            if k == Kind::Record || k == Kind::Union {
                rec_ty = Some(e.ty);
            }
        }
        let rec_ty = match rec_ty {
            Some(t) => t,
            None => return Ok(None),
        };
        if let Some(fld) = self.decls.field(system, rec_ty, &fld_name)? {
            return Ok(Some((rec_ty, fld_name, fld.ty)));
        }
        Ok(None)
    }

    fn nested_cursor_from(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut ty: u32,
        mut dnode: u32,
        stack: &mut [(u32, u32, u32); 8],
    ) -> Result<usize, Fault> {
        let mut depth = 0usize;
        while dnode != NO_NODE && depth < stack.len() {
            let k = self.types.get(ty).kind;
            if k == Kind::Array && is_head(system, nodes, dnode, b"at")? {
                let idx_node = child(system, nodes, dnode, 1)?;
                let lo = match self.constant_value(system, nodes, idx_node)? {
                    Some(x) if x >= 0 => x as u32,
                    _ => break,
                };
                let hi_node = next(system, nodes, idx_node)?;
                let hi = if hi_node != NO_NODE {
                    match self.constant_value(system, nodes, hi_node)? {
                        Some(x) if x >= lo as i128 => x as u32,
                        _ => break,
                    }
                } else {
                    lo
                };
                stack[depth] = (ty, hi, hi + 1);
                depth += 1;
                ty = self.types.get(ty).inner;
                dnode = next(system, nodes, dnode)?;
            } else if k == Kind::Record || k == Kind::Union {
                let sym = match symbol(system, nodes, dnode)? {
                    Some(s) => s,
                    None => break,
                };
                let fname = match Name::from(&sym.get()[1..]) {
                    Some(n) => n,
                    None => break,
                };
                let (fpos, field, fdirect) = match self.find_field_step(system, ty, &fname)? {
                    Some(step) => step,
                    None => break,
                };
                let next_idx = if k == Kind::Union { u32::MAX } else { fpos + 1 };
                stack[depth] = (ty, fpos, next_idx);
                depth += 1;
                ty = field.ty;
                if fdirect {
                    dnode = next(system, nodes, dnode)?;
                }
            } else {
                break;
            }
        }
        Ok(depth)
    }

    #[allow(clippy::too_many_arguments)]
    fn new_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        p: u32,
        v: u32,
        one: u32,
        op: &[u8],
        pt: u32,
    ) -> Result<(), Fault> {
        if op.is_empty() {
            return self.value(system, nodes, v, pt);
        }
        if self.types.is_pointer(pt) {
            if op != b"add" && op != b"sub" {
                return Err(self.uncovered(&[b"this operator on a pointer"]));
            }
            let e = self.types.get(pt);
            if self.types.get(e.inner).kind == Kind::Function {
                return Err(self.uncovered(&[b"arithmetic on `void *` or function pointers"]));
            }
            self.w(system, b"(addr-of (index ")?;
            self.place(system, nodes, p)?;
            self.w(system, b" ")?;
            if one != NO_NODE {
                self.w(
                    system,
                    if op == b"add" {
                        b"(the isize 1)"
                    } else {
                        b"(the isize -1)"
                    },
                )?;
            } else if op == b"sub" {
                if let Some(x) = self.constant_value(system, nodes, v)? {
                    self.literal(system, ISIZE, -x)?;
                } else {
                    self.w(system, b"(sub.trap (the isize 0) ")?;
                    self.value(system, nodes, v, ISIZE)?;
                    self.w(system, b")")?;
                }
            } else {
                let it = self.type_of(system, nodes, v)?;
                let it = self.promote(it);
                self.value(system, nodes, v, it)?;
            }
            return self.w(system, b"))");
        }
        let vt = if one != NO_NODE {
            I32
        } else {
            self.type_of(system, nodes, v)?
        };
        let c = if op == b"shl" || op == b"shr" {
            self.promote(pt)
        } else {
            self.common(pt, vt)
        };
        if self.types.get(c).kind == Kind::Float && op == b"rem" {
            return Err(self.uncovered(&[b"`%` on floating values"]));
        }
        self.open(system, c, pt)?;
        let vol = self.volatile_place(system, nodes, p)?;
        if op == b"shl" && !self.types.get(c).signed && !self.flags.wrapv && one == NO_NODE {
            let shift = self.unsigned_shl_start(system, nodes, v, c)?;
            self.open(system, pt, c)?;
            match vol {
                0 => self.place(system, nodes, p)?,
                1 => {
                    self.w(system, b"(deref ")?;
                    self.place(system, nodes, p)?;
                    self.w(system, b")")?;
                }
                _ => {
                    self.w(system, b"(deref (deref ")?;
                    self.volatile_view(system, nodes, p)?;
                    self.w(system, b"))")?;
                }
            }
            self.close(system, pt, c)?;
            self.unsigned_shl_end(system, nodes, v, c, &shift)?;
            return self.close(system, c, pt);
        }
        let name: Name = if op == b"shl" {
            Name::from(if self.flags.wrapv {
                b"shl.mask"
            } else {
                b"shl.trap"
            })
            .unwrap_or(Name::new())
        } else if op == b"shr" {
            if self.types.get(c).signed {
                Name::from(b"sar.trap").unwrap_or(Name::new())
            } else {
                Name::from(b"shr.trap").unwrap_or(Name::new())
            }
        } else {
            self.operator(op, c)
        };
        self.w(system, b"(")?;
        self.w(system, name.get())?;
        self.w(system, b" ")?;
        self.open(system, pt, c)?;
        match vol {
            0 => self.place(system, nodes, p)?,
            1 => {
                self.w(system, b"(deref ")?;
                self.place(system, nodes, p)?;
                self.w(system, b")")?;
            }
            _ => {
                self.w(system, b"(deref (deref ")?;
                self.volatile_view(system, nodes, p)?;
                self.w(system, b"))")?;
            }
        }
        self.close(system, pt, c)?;
        self.w(system, b" ")?;
        if one != NO_NODE {
            self.one(system, c)?;
        } else {
            self.value(system, nodes, v, c)?;
        }
        self.w(system, b")")?;
        self.close(system, c, pt)
    }

    fn occurrences(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        name: &Name,
    ) -> Result<u32, Fault> {
        if let Some(s) = symbol(system, nodes, index)? {
            return Ok(if s == *name { 1 } else { 0 });
        }
        let mut n = 0;
        if head(system, nodes, index)?.is_some() {
            let mut c = child(system, nodes, index, 1)?;
            while c != NO_NODE {
                n += self.occurrences(system, nodes, c, name)?;
                c = next(system, nodes, c)?;
            }
        }
        Ok(n)
    }

    fn plain_atomic(&mut self, system: &mut System) -> Result<(), Fault> {
        self.w(system, b"^{:atom/call :generic} ")
    }

    fn pointer_arithmetic(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        subtract: bool,
        p: u32,
        i: u32,
        t: u32,
    ) -> Result<(), Fault> {
        let it = self.type_of(system, nodes, i)?;
        let it = self.decay(it)?;
        if subtract && self.types.is_pointer(it) {
            let pt = self.type_of(system, nodes, p)?;
            let pt = self.decay(pt)?;
            let inner_size = self.types.get(self.types.get(pt).inner).size;
            let size = if inner_size == 0 { 1 } else { inner_size };
            self.w(system, b"(div.trap (sub.wrap (cast isize ")?;
            self.emit(system, nodes, p)?;
            self.w(system, b") (cast isize ")?;
            self.emit(system, nodes, i)?;
            self.w(system, b")) (the isize ")?;
            self.number(system, size as i128)?;
            return self.w(system, b"))");
        }
        let pt = self.types.get(t);
        let is_fn_ptr = self.types.get(pt.inner).kind == Kind::Function;
        if is_fn_ptr {
            self.w(system, b"(cast ")?;
            self.spell(system, t)?;
            self.w(system, b" (addr-of (index (cast (ptr u8) ")?;
            self.emit(system, nodes, p)?;
            self.w(system, b") ")?;
        } else {
            self.w(system, b"(addr-of (index ")?;
            self.emit(system, nodes, p)?;
            self.w(system, b" ")?;
        }
        if subtract {
            if let Some(v) = self.constant_value(system, nodes, i)? {
                self.literal(system, ISIZE, -v)?;
            } else {
                self.w(system, b"(sub.trap (the isize 0) ")?;
                self.value(system, nodes, i, ISIZE)?;
                self.w(system, b")")?;
            }
        } else {
            let pi = self.promote(it);
            self.value(system, nodes, i, pi)?;
        }
        if is_fn_ptr {
            self.w(system, b")))")
        } else {
            self.w(system, b"))")
        }
    }

    fn record_initializer(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        init: u32,
        ty: u32,
        constant: bool,
    ) -> Result<(), Fault> {
        let mut c = first(system, nodes, init)?;
        self.record_initializer_from(system, nodes, &mut c, ty, constant, false)
    }

    fn record_initializer_from(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        cursor: &mut u32,
        ty: u32,
        constant: bool,
        elided: bool,
    ) -> Result<(), Fault> {
        let union = self.types.get(ty).kind == Kind::Union;
        self.w(system, b"(make ")?;
        self.spell(system, ty)?;
        self.w(system, b" {")?;
        let mut position = 0;
        let mut written = 0;
        let mut consumed = [NO_NODE; 64];
        let mut consumed_count = 0usize;
        while *cursor != NO_NODE {
            let c = *cursor;
            let mut already_done = false;
            let mut ci = 0usize;
            while ci < consumed_count {
                if consumed[ci] == c {
                    already_done = true;
                    break;
                }
                ci += 1;
            }
            if already_done {
                *cursor = next(system, nodes, c)?;
                continue;
            }
            let mut v = c;
            let is_desig = is_head(system, nodes, c, b"designate")?;
            if elided && is_desig {
                break;
            }
            let field = if is_desig {
                let d = child(system, nodes, c, 1)?;
                let d0 = first(system, nodes, d)?;
                let k = match symbol(system, nodes, d0)? {
                    Some(k) => k,
                    None => return Err(self.uncovered(&[b"this designator"])),
                };
                let name = match Name::from(&k.get()[1..]) {
                    Some(n) => n,
                    None => return Err(self.uncovered(&[b"this designator"])),
                };
                let (pos, outer_field, direct) = match self.find_field_step(system, ty, &name)? {
                    Some(step) => step,
                    None => {
                        return Err(self.uncovered(&[
                            b"field `",
                            name.get(),
                            b"` of a type without it",
                        ]));
                    }
                };
                if !direct || next(system, nodes, d0)? != NO_NODE {
                    let mut group = [NestedItem::empty(); 32];
                    let mut gcount = 0usize;
                    let mut cstack = [(0u32, 0u32, 0u32); 8];
                    let mut cdepth = 0usize;
                    let mut last_in_group = false;
                    let mut scan = c;
                    while scan != NO_NODE {
                        if is_head(system, nodes, scan, b"designate")? {
                            let sd = child(system, nodes, scan, 1)?;
                            let sd0 = first(system, nodes, sd)?;
                            if let Some(sk) = symbol(system, nodes, sd0)?
                                && let Some(sname) = Name::from(&sk.get()[1..])
                                && let Some((spos, _, sdirect)) =
                                    self.find_field_step(system, ty, &sname)?
                                && spos == pos
                            {
                                let next_d = if sdirect {
                                    next(system, nodes, sd0)?
                                } else {
                                    sd0
                                };
                                if next_d != NO_NODE {
                                    if gcount >= group.len() {
                                        return Err(self.uncovered(&[
                                            b"more than 32 grouped nested designators",
                                        ]));
                                    }
                                    let sv = child(system, nodes, scan, 2)?;
                                    group[gcount] = NestedItem::desig(next_d, sv);
                                    gcount += 1;
                                    if scan != c {
                                        if consumed_count >= consumed.len() {
                                            return Err(self.uncovered(&[
                                                b"more than 64 non-consecutive grouped designators",
                                            ]));
                                        }
                                        consumed[consumed_count] = scan;
                                        consumed_count += 1;
                                    }
                                    cdepth = self.nested_cursor_from(
                                        system,
                                        nodes,
                                        outer_field.ty,
                                        next_d,
                                        &mut cstack,
                                    )?;
                                    last_in_group = true;
                                } else {
                                    last_in_group = false;
                                }
                            } else {
                                last_in_group = false;
                            }
                        } else if last_in_group {
                            while cdepth > 0 {
                                let (st_ty, _, next_idx) = cstack[cdepth - 1];
                                let st_k = self.types.get(st_ty).kind;
                                let has_next = if st_k == Kind::Union {
                                    false
                                } else if st_k == Kind::Record {
                                    self.decls.nth_field(system, st_ty, next_idx)?.is_some()
                                } else if st_k == Kind::Array {
                                    (next_idx as u64) < self.types.get(st_ty).length
                                } else {
                                    false
                                };
                                if has_next {
                                    break;
                                }
                                cdepth -= 1;
                            }
                            if cdepth == 0 {
                                break;
                            }
                            if gcount >= group.len() {
                                return Err(
                                    self.uncovered(&[b"more than 32 grouped nested designators"])
                                );
                            }
                            let mut path = [0u32; 8];
                            let mut pi = 0usize;
                            while pi + 1 < cdepth {
                                path[pi] = cstack[pi].1;
                                pi += 1;
                            }
                            let cur_idx = cstack[cdepth - 1].2;
                            path[cdepth - 1] = cur_idx;
                            cstack[cdepth - 1].1 = cur_idx;
                            cstack[cdepth - 1].2 = cur_idx + 1;
                            group[gcount] = NestedItem::positional(path, cdepth as u8, scan);
                            gcount += 1;
                            if scan != c {
                                if consumed_count >= consumed.len() {
                                    return Err(self.uncovered(&[
                                        b"more than 64 non-consecutive grouped designators",
                                    ]));
                                }
                                consumed[consumed_count] = scan;
                                consumed_count += 1;
                            }
                        } else {
                            break;
                        }
                        scan = next(system, nodes, scan)?;
                    }
                    if written > 0 {
                        self.w(system, b", ")?;
                    }
                    self.w(system, b":")?;
                    self.w(system, outer_field.name.get())?;
                    self.w(system, b" ")?;
                    self.emit_nested_value(
                        system,
                        nodes,
                        &group[..gcount],
                        outer_field.ty,
                        constant,
                        0,
                    )?;
                    written += 1;
                    position = pos + 1;
                    *cursor = next(system, nodes, c)?;
                    continue;
                }
                v = child(system, nodes, c, 2)?;
                position = pos;
                Some(outer_field)
            } else {
                self.decls.nth_field(system, ty, position)?
            };
            let f = match field {
                Some(f) => f,
                None => {
                    if elided {
                        break;
                    }
                    return Err(self.uncovered(&[b"more initializers than fields"]));
                }
            };
            if union && written > 0 {
                if elided {
                    break;
                }
                return Err(self.uncovered(&[b"more than one initializer for a union"]));
            }
            if written > 0 {
                self.w(system, b", ")?;
            }
            self.w(system, b":")?;
            self.w(system, f.name.get())?;
            self.w(system, b" ")?;
            if self.is_aggregate(f.ty) && !is_vector(system, nodes, v)? {
                let vk = get(system, nodes, v)?.kind;
                let is_char_str = (vk == Atom::Text || vk == Atom::Bytes) && {
                    let fe = self.types.get(f.ty);
                    fe.kind == Kind::Array && {
                        let ce = self.types.get(fe.inner);
                        ce.kind == Kind::Int && ce.size == 1
                    }
                };
                if !is_char_str {
                    let vt = self.type_of(system, nodes, v)?;
                    if self.types.unqualified(vt)? != self.types.unqualified(f.ty)? {
                        let fk = self.types.get(f.ty).kind;
                        if (fk == Kind::Record || fk == Kind::Union) && !is_desig {
                            self.record_initializer_from(
                                system, nodes, cursor, f.ty, constant, true,
                            )?;
                            written += 1;
                            position += 1;
                            continue;
                        }
                        if fk == Kind::Array && !is_desig {
                            let arr_t = self.types.get(f.ty);
                            self.w(system, b"(make ")?;
                            self.spell(system, f.ty)?;
                            let mut ai: u64 = 0;
                            while ai < arr_t.length && *cursor != NO_NODE {
                                let elem = *cursor;
                                if is_head(system, nodes, elem, b"designate")? {
                                    break;
                                }
                                self.w(system, b" ")?;
                                self.initializer(system, nodes, elem, arr_t.inner, constant)?;
                                *cursor = next(system, nodes, elem)?;
                                ai += 1;
                            }
                            while ai < arr_t.length {
                                self.w(system, b" ")?;
                                self.zero(system, arr_t.inner)?;
                                ai += 1;
                            }
                            self.w(system, b")")?;
                            written += 1;
                            position += 1;
                            continue;
                        }
                        return Err(self.uncovered(&[b"initializers with braces left out"]));
                    }
                }
            }
            let mut ref_init = false;
            if self.cpp && self.types.get(f.ty).kind == Kind::Pointer {
                let inner = self.types.get(f.ty).inner;
                let vt = self.type_of(system, nodes, v)?;
                if self.types.get(vt).kind != Kind::Pointer
                    && self.types.unqualified(vt)? == self.types.unqualified(inner)?
                {
                    self.emit_addr_of(system, nodes, v)?;
                    ref_init = true;
                }
            }
            if !ref_init {
                self.initializer(system, nodes, v, f.ty, constant)?;
            }
            written += 1;
            position += 1;
            *cursor = next(system, nodes, c)?;
        }
        self.w(system, b"})")
    }

    fn resolve_field_path(
        &mut self,
        system: &mut System,
        record: u32,
        name: &Name,
        path: &mut [Name; 12],
        depth: usize,
    ) -> Result<Option<(u32, usize)>, Fault> {
        if let Some(field) = self.decls.field(system, record, name)? {
            return Ok(Some((field.ty, depth)));
        }
        if depth >= 12 {
            return Ok(None);
        }
        let mut n = 0u32;
        while let Some(sub) = self.decls.nth_field(system, record, n)? {
            if sub.name.get().starts_with(b"__anon_") {
                path[depth] = sub.name;
                if let Some(found) =
                    self.resolve_field_path(system, sub.ty, name, path, depth + 1)?
                {
                    return Ok(Some(found));
                }
            }
            n += 1;
        }
        Ok(None)
    }

    fn restored(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
        f: u32,
    ) -> Result<bool, Fault> {
        let origin = lookup(system, nodes, map, b":origin")?;
        let left = is_head(system, nodes, f, b"shl")?;
        if origin == NO_NODE || !left && !is_head(system, nodes, f, b"shr")? {
            return Ok(false);
        }
        let form = lookup(system, nodes, origin, b":form")?;
        let l = match symbol(system, nodes, form)? {
            Some(s) => match lower::find(s.get()) {
                Some(l) => l,
                None => return Ok(false),
            },
            None => return Ok(false),
        };
        let x = child(system, nodes, f, 1)?;
        let amount = next(system, nodes, x)?;
        if !is_head(system, nodes, amount, b"and")? {
            return Ok(false);
        }
        let y = child(system, nodes, amount, 1)?;
        let m = next(system, nodes, y)?;
        let t = self.type_of(system, nodes, f)?;
        let e = self.types.get(t);
        let mask = match self.constant_value(system, nodes, m)? {
            Some(v) if v >= 0 => v as u128,
            _ => return Ok(false),
        };
        let to: &[u8] = match (left, e.signed) {
            (true, false) => b"shl.trap",
            (true, true) => return Ok(false),
            (false, true) => b"sar.trap",
            (false, false) => b"shr.trap",
        };
        if e.kind != Kind::Int || !lower::restores(l, to, mask, (e.size * 8) as u32) {
            return Ok(false);
        }
        self.w(system, b"(")?;
        self.w(system, l.head)?;
        self.w(system, b" ")?;
        self.value(system, nodes, x, t)?;
        self.w(system, b" ")?;
        self.value(system, nodes, y, t)?;
        self.w(system, b")")?;
        Ok(true)
    }

    fn same(&self, from: u32, to: u32) -> bool {
        if !self.types.is_pointer(from) || !self.types.is_pointer(to) {
            return false;
        }
        let fi = self.types.get(self.types.get(from).inner);
        let ti = self.types.get(self.types.get(to).inner);
        let f_unsized = fi.kind == Kind::Array && fi.length == crate::typing::types::NO_LENGTH;
        let t_unsized = ti.kind == Kind::Array && ti.length == crate::typing::types::NO_LENGTH;
        if f_unsized != t_unsized {
            return false;
        }
        let mut a = Text::new();
        let mut b = Text::new();
        self.types.spell(from, &mut a);
        self.types.spell(to, &mut b);
        a.get() == b.get()
    }

    fn same_pure_target(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        a: u32,
        b: u32,
    ) -> Result<bool, Fault> {
        if let Some(sa) = symbol(system, nodes, a)?
            && let Some(sb) = symbol(system, nodes, b)?
        {
            return Ok(sa == sb);
        }
        if is_head(system, nodes, a, b"addr-of")? && is_head(system, nodes, b, b"addr-of")? {
            let xa = child(system, nodes, a, 1)?;
            let xb = child(system, nodes, b, 1)?;
            if let Some(sa) = symbol(system, nodes, xa)?
                && let Some(sb) = symbol(system, nodes, xb)?
            {
                return Ok(sa == sb);
            }
        }
        Ok(false)
    }

    fn store(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        p: u32,
        v: u32,
        one: u32,
        op: &[u8],
    ) -> Result<(), Fault> {
        if op.is_empty()
            && one == NO_NODE
            && let Some(s) = symbol(system, nodes, p)?
            && self.local(&s).is_none()
            && let Some(reg) = self.global_reg(&s)
        {
            let tmp = self.tag(b"reg", b"");
            self.w(system, b"(let [")?;
            self.w(system, tmp.get())?;
            self.w(system, b" (cast usize ")?;
            self.emit(system, nodes, v)?;
            self.w(system, b")] (asm {:volatile true} [(in \"r\" ")?;
            self.w(system, tmp.get())?;
            self.w(system, b")] \"mv ")?;
            self.w(system, reg.get())?;
            return self.w(system, b", %0\"))");
        }
        let tie_callee =
            if self.cpp && op.is_empty() && one == NO_NODE && is_head(system, nodes, p, b"call")? {
                let c1 = child(system, nodes, p, 1)?;
                symbol(system, nodes, c1)?
            } else {
                None
            };
        if let Some(callee) = tie_callee
            && (callee.get().starts_with(b"cxx/_ZNSt3__13tieI")
                || callee.get().starts_with(b"cxx/_ZNSt3tieI"))
        {
            let vt = self.type_of(system, nodes, v)?;
            let t = self.tag(b"tie", b"");
            self.w(system, b"(let [")?;
            self.w(system, t.get())?;
            self.w(system, b" ")?;
            self.emit(system, nodes, v)?;
            self.w(system, b"]")?;
            let (is_tuple, impl_ty) = match self.decls.nth_field(system, vt, 0)? {
                Some(f) if f.name.is(b"__base_") => (true, f.ty),
                _ => (false, vt),
            };
            let mut arg = child(system, nodes, p, 2)?;
            let mut idx = 0u32;
            let mut wrote_any = false;
            while arg != NO_NODE {
                let target = if is_head(system, nodes, arg, b"borrow-mut")?
                    || is_head(system, nodes, arg, b"borrow")?
                {
                    child(system, nodes, arg, 1)?
                } else {
                    arg
                };
                let ignored = match symbol(system, nodes, target)? {
                    Some(s) => s.get().ends_with(b"6ignoreE"),
                    None => false,
                };
                if !ignored && let Some(fld) = self.decls.nth_field(system, impl_ty, idx)? {
                    self.w(system, b" (set! ")?;
                    self.place(system, nodes, target)?;
                    self.w(system, b" ")?;
                    if is_tuple {
                        if let Some(val_fld) = self.decls.nth_field(system, fld.ty, 0)? {
                            self.w(system, b"(field (field (field ")?;
                            self.w(system, t.get())?;
                            self.w(system, b" __base_) ")?;
                            self.w(system, fld.name.get())?;
                            self.w(system, b") ")?;
                            self.w(system, val_fld.name.get())?;
                            self.w(system, b")")?;
                        } else {
                            self.w(system, b"(field (field ")?;
                            self.w(system, t.get())?;
                            self.w(system, b" __base_) ")?;
                            self.w(system, fld.name.get())?;
                            self.w(system, b")")?;
                        }
                    } else {
                        self.w(system, b"(field ")?;
                        self.w(system, t.get())?;
                        self.w(system, b" ")?;
                        self.w(system, fld.name.get())?;
                        self.w(system, b")")?;
                    }
                    self.w(system, b")")?;
                    wrote_any = true;
                }
                idx += 1;
                arg = next(system, nodes, arg)?;
            }
            if !wrote_any {
                self.w(system, b" (begin)")?;
            }
            return self.w(system, b")");
        }
        let pt = self.type_of(system, nodes, p)?;
        let k = self.types.get(pt).kind;
        if k == Kind::Array || k == Kind::Vla || k == Kind::Fam || k == Kind::Function {
            return Err(self.uncovered(&[b"assignment to an array"]));
        }
        let pure = self.pure(system, nodes, p)?;
        let saved_node = self.subst_node;
        let saved = self.subst;
        if !pure {
            let mut lift = p;
            while let Some(h) = head(system, nodes, lift)? {
                if h.is(b"field") {
                    lift = child(system, nodes, lift, 1)?;
                } else if h.is(b"meta") {
                    let m = child(system, nodes, lift, 1)?;
                    lift = next(system, nodes, m)?;
                } else {
                    break;
                }
            }
            let t = self.tag(b"t", b"");
            self.w(system, b"(let [")?;
            self.w(system, t.get())?;
            self.w(system, b" (addr-of ")?;
            self.place(system, nodes, lift)?;
            self.w(system, b")] ")?;
            self.subst_node = lift;
            self.subst = t.name();
        }
        match self.volatile_place(system, nodes, p)? {
            0 => {
                self.w(system, b"(set! ")?;
                self.place(system, nodes, p)?;
            }
            ATOMIC_PLACE => {
                if !op.is_empty() || one != NO_NODE {
                    return Err(self.uncovered(&[b"a compound assignment or `++`/`--` of an `_Atomic` object: use `atomic_fetch_add` and its kin"]));
                }
                self.plain_atomic(system)?;
                self.w(system, b"(reset! ")?;
                self.place(system, nodes, p)?;
            }
            1 => {
                self.w(system, b"(vreset! ")?;
                self.place(system, nodes, p)?;
            }
            _ => {
                self.w(system, b"(vreset! ")?;
                self.volatile_view(system, nodes, p)?;
            }
        }
        self.w(system, b" ")?;
        self.new_value(system, nodes, p, v, one, op, pt)?;
        self.w(system, b")")?;
        if !pure {
            self.w(system, b")")?;
        }
        self.subst_node = saved_node;
        self.subst = saved;
        Ok(())
    }

    pub(crate) fn string(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        let node = get(system, nodes, index)?;
        if node.kind != Atom::Text && node.kind != Atom::Bytes {
            return Err(self.uncovered(&[b"this string literal"]));
        }
        let n = node.text_length;
        self.strings += 1;
        let mut name = Text::new();
        name.put(b"str.");
        name.number(self.strings as i64);
        self.w(system, name.get())?;
        self.deferred += 1;
        let (meta, element): (&[u8], &[u8]) = if self.cpp {
            (b", :cpp/const [0]} ", b"char ")
        } else {
            (b"} ", b"u8 ")
        };
        self.w(system, b"(def ^{:static true, :private true")?;
        self.w(system, meta)?;
        self.w(system, name.get())?;
        self.w(system, b" (array ")?;
        self.w(system, element)?;
        self.number(system, n as i128 + 1)?;
        self.w(system, b") (make (array ")?;
        self.w(system, element)?;
        self.number(system, n as i128 + 1)?;
        self.w(system, b")")?;
        let mut i = 0u64;
        while i < n {
            let byte = match nodes.value(system, &node, i) {
                Ok(b) => b,
                Err(_) => return Err(Fault::new(b"C006", b"string byte read failed")),
            };
            self.w(system, b" ")?;
            self.number(system, byte as i128)?;
            i += 1;
        }
        self.w(system, b" 0))\n")?;
        self.deferred -= 1;
        Ok(())
    }

    fn string_bytes(&mut self, system: &mut System, b: &[u8]) -> Result<(), Fault> {
        let n = b.len();
        self.strings += 1;
        let mut name = Text::new();
        name.put(b"str.");
        name.number(self.strings as i64);
        self.w(system, name.get())?;
        self.deferred += 1;
        let (meta, element): (&[u8], &[u8]) = if self.cpp {
            (b", :cpp/const [0]} ", b"char ")
        } else {
            (b"} ", b"u8 ")
        };
        self.w(system, b"(def ^{:static true, :private true")?;
        self.w(system, meta)?;
        self.w(system, name.get())?;
        self.w(system, b" (array ")?;
        self.w(system, element)?;
        self.number(system, n as i128 + 1)?;
        self.w(system, b") (make (array ")?;
        self.w(system, element)?;
        self.number(system, n as i128 + 1)?;
        self.w(system, b")")?;
        let mut i = 0;
        while i < n {
            self.w(system, b" ")?;
            self.number(system, b[i] as i128)?;
            i += 1;
        }
        self.w(system, b" 0))\n")?;
        self.deferred -= 1;
        Ok(())
    }

    fn string_initializer(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        init: u32,
        ty: u32,
    ) -> Result<(), Fault> {
        let t = self.types.get(ty);
        let e = self.types.get(t.inner);
        if e.kind != Kind::Int || e.size != 1 {
            return Err(self.uncovered(&[b"a string initializing a non-`char` array"]));
        }
        let node = get(system, nodes, init)?;
        let k = if node.kind == Atom::Text || node.kind == Atom::Bytes {
            node.text_length
        } else {
            0
        };
        if k > t.length {
            return Err(self.uncovered(&[b"a string longer than its array"]));
        }
        self.w(system, b"(make ")?;
        self.spell(system, ty)?;
        let mut i = 0u64;
        while i < k {
            let byte = match nodes.value(system, &node, i) {
                Ok(b) => b,
                Err(_) => return Err(Fault::new(b"C006", b"string byte read failed")),
            };
            self.w(system, b" ")?;
            self.literal(system, t.inner, byte as i128)?;
            i += 1;
        }
        while i < t.length {
            self.w(system, b" ")?;
            self.literal(system, t.inner, 0)?;
            i += 1;
        }
        self.w(system, b")")
    }

    pub(crate) fn type_of_node(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Fault> {
        if index == NO_NODE {
            return Err(self.uncovered(&[b"a missing expression"]));
        }
        let n = get(system, nodes, index)?;
        match n.kind {
            Atom::Integer => return Ok(I32),
            Atom::Boolean => return Ok(BOOL),
            Atom::Text | Atom::Bytes => {
                let c = self.types.char();
                return self.types.array(c, n.text_length + 1);
            }
            Atom::Symbol => {
                let s = match symbol(system, nodes, index)? {
                    Some(s) => s,
                    None => return Err(self.uncovered(&[b"a symbol"])),
                };
                if s.is(b"true") || s.is(b"false") {
                    return Ok(BOOL);
                }
                if let Some(l) = self.local(&s) {
                    return Ok(l.ty);
                }
                if !self.quiet && self.is_left_out(s.get()) {
                    return Err(self.uncovered(&[
                        b"a use of `",
                        s.get(),
                        b"`, a header's declaration left out as not covered",
                    ]));
                }
                return match self.decls.find(system, &s)? {
                    Some(e) if e.meaning != Meaning::Typedef => Ok(e.ty),
                    _ if self.is_left_out(s.get()) => Err(self.uncovered(&[
                        b"a use of `",
                        s.get(),
                        b"`, a header's declaration left out as not covered",
                    ])),
                    _ => Err(self.uncovered(&[b"undeclared name `", s.get(), b"`"])),
                };
            }
            _ => {}
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Err(self.uncovered(&[b"an expression that is not a list"])),
        };
        let a = child(system, nodes, index, 1)?;
        let b = next(system, nodes, a)?;
        let w = h.get();
        match w {
            b"the" => self.ctype(system, nodes, a),
            b"meta" => self.type_of(system, nodes, b),
            b"add" | b"sub" => {
                let x = self.type_of(system, nodes, a)?;
                let x = self.decay(x)?;
                let y = self.type_of(system, nodes, b)?;
                let y = self.decay(y)?;
                let px = self.types.is_pointer(x);
                let py = self.types.is_pointer(y);
                if px && py {
                    return Ok(ISIZE);
                }
                if px {
                    return Ok(x);
                }
                if py {
                    return Ok(y);
                }
                Ok(self.common(x, y))
            }
            b"mul" | b"div" | b"rem" | b"and" | b"or" | b"xor" => {
                let x = self.type_of(system, nodes, a)?;
                let y = self.type_of(system, nodes, b)?;
                Ok(self.common(x, y))
            }
            b"shl" | b"shr" => {
                let x = self.type_of(system, nodes, a)?;
                Ok(self.promote(x))
            }
            b"lt" | b"le" | b"gt" | b"ge" | b"eq" | b"ne" | b"and-then" | b"or-else" => Ok(I32),
            b"neg" | b"pos" | b"not" => {
                let x = self.type_of(system, nodes, a)?;
                Ok(self.promote(x))
            }
            b"complex-real" | b"complex-imag" => {
                let x = self.type_of(system, nodes, a)?;
                let e = self.types.get(x);
                if e.kind == Kind::Complex || e.kind == Kind::Imaginary {
                    Ok(e.inner)
                } else {
                    Ok(x)
                }
            }
            b"complex-make" => {
                let x = self.type_of(system, nodes, a)?;
                let y = self.type_of(system, nodes, b)?;
                let c = self.common(x, y);
                let base = if self.types.get(c).kind == Kind::Float {
                    c
                } else {
                    F64
                };
                self.types.complex(base)
            }
            b"pretty-function" => {
                let c = self.types.char();
                self.types.array(c, 3)
            }
            b"va-arg" => self.ctype(system, nodes, b),
            b"deref" => {
                let x = self.type_of(system, nodes, a)?;
                let x = self.decay(x)?;
                let e = self.types.get(x);
                if e.kind != Kind::Pointer {
                    return Err(self.uncovered(&[b"`*` on a value that is not a pointer"]));
                }
                Ok(e.inner)
            }
            b"index" => {
                let x = self.type_of(system, nodes, a)?;
                let x = self.decay(x)?;
                let e = self.types.get(x);
                if e.kind == Kind::Pointer {
                    return Ok(e.inner);
                }
                let y = self.type_of(system, nodes, b)?;
                let y = self.decay(y)?;
                let f = self.types.get(y);
                if f.kind == Kind::Pointer {
                    return Ok(f.inner);
                }
                Err(self.uncovered(&[b"`[]` on a value that is not a pointer or array"]))
            }
            b"addr-of" => {
                if let Some((_, _, fty)) = self.member_ptr_target(system, nodes, a)? {
                    return self.types.member_ptr(fty);
                }
                let x = self.type_of(system, nodes, a)?;
                self.types.pointer(x)
            }
            b"member-access" => {
                let mp = self.type_of(system, nodes, b)?;
                let fty = self.types.get(mp).inner;
                if fty != 0 {
                    return Ok(fty);
                }
                Err(self.uncovered(&[b"pointer-to-member access"]))
            }
            b"field" => {
                let x = self.type_of(system, nodes, a)?;
                let f = match symbol(system, nodes, b)? {
                    Some(f) => f,
                    None => return Err(self.uncovered(&[b"a field access without a name"])),
                };
                let mut path = [Name::new(); 12];
                match self.resolve_field_path(system, x, &f, &mut path, 0)? {
                    Some((fty, _)) => Ok(fty),
                    None => Err(self.uncovered(&[b"field `", f.get(), b"` of a type without it"])),
                }
            }
            b"call" => {
                if let Some(n) = self.builtin_name(system, nodes, index)? {
                    return self.builtin_type(system, nodes, &n, index);
                }
                let f = self.callee(system, nodes, a)?;
                Ok(self.types.get(f).inner)
            }
            b"label-address" => Ok(LABEL),
            b"elvis" => {
                let x = self.type_of(system, nodes, a)?;
                let x = self.decay(x)?;
                let y = self.type_of(system, nodes, b)?;
                let y = self.decay(y)?;
                if self.types.is_arithmetic(x) && self.types.is_arithmetic(y) {
                    return Ok(self.common(x, y));
                }
                Ok(x)
            }
            b"generic" => {
                let s = self.select(system, nodes, index)?;
                self.type_of(system, nodes, s)
            }
            b"compound-literal" => self.compound_type(system, nodes, index),
            b"offsetof" => Ok(USIZE),
            b"types-compatible?" => Ok(I32),
            b"set!" | b"set-op!" => {
                let p = if w == b"set!" { a } else { b };
                self.type_of(system, nodes, p)
            }
            b"pre-inc" | b"post-inc" | b"pre-dec" | b"post-dec" => self.type_of(system, nodes, a),
            b"if" => {
                let c = next(system, nodes, b)?;
                let x = self.type_of(system, nodes, b)?;
                let x = self.decay(x)?;
                let y = self.type_of(system, nodes, c)?;
                let y = self.decay(y)?;
                let ex = self.types.get(x);
                let ey = self.types.get(y);
                if ex.kind == Kind::Pointer
                    && ex.owner != 0
                    && ey.kind != Kind::Pointer
                    && self.types.plain(ex.inner) == self.types.plain(y)
                {
                    return Ok(y);
                }
                if ey.kind == Kind::Pointer
                    && ey.owner != 0
                    && ex.kind != Kind::Pointer
                    && self.types.plain(ey.inner) == self.types.plain(x)
                {
                    return Ok(x);
                }
                if self.types.is_arithmetic(x) && self.types.is_arithmetic(y) {
                    return Ok(self.common(x, y));
                }
                if self.types.is_pointer(x) && self.types.is_pointer(y) {
                    let x_void = self.types.get(ex.inner).kind == Kind::Void;
                    let y_void = self.types.get(ey.inner).kind == Kind::Void;
                    if x_void && !y_void && self.is_null_ptr_const(system, nodes, b)? {
                        return Ok(y);
                    }
                    if y_void && !x_void && self.is_null_ptr_const(system, nodes, c)? {
                        return Ok(x);
                    }
                    if x_void {
                        return Ok(x);
                    }
                    if y_void {
                        return Ok(y);
                    }
                    return Ok(x);
                }
                if self.types.is_pointer(x) {
                    return Ok(x);
                }
                if self.types.is_pointer(y) {
                    return Ok(y);
                }
                if self.cpp
                    && ex.kind == Kind::Record
                    && ey.kind == Kind::Record
                    && (ex.name.get() == b"std.__1.nullopt_t"
                        || ex.name.get() == b"std.nullopt_t"
                        || ex.name.get().ends_with(b".nullopt_t"))
                {
                    return Ok(y);
                }
                Ok(x)
            }
            b"begin" => {
                if self.is_statement(system, nodes, index)? {
                    return self.statement_expression_type(system, nodes, index);
                }
                let mut last = a;
                let mut c = a;
                while c != NO_NODE {
                    last = c;
                    c = next(system, nodes, c)?;
                }
                if last == NO_NODE {
                    return Ok(VOID);
                }
                self.type_of(system, nodes, last)
            }
            b"cast" => {
                if crate::typing::statements::is_auto_shape(system, nodes, a)? {
                    return self.type_of(system, nodes, b);
                }
                self.ctype(system, nodes, a)
            }
            b"sizeof" | b"alignof" => Ok(USIZE),
            b"wide" | b"utf16" | b"utf32" => {
                let elem = self.wide_element(w);
                let count = self.wide_string_len(system, nodes, a)?;
                self.types.array(elem, count + 1)
            }
            _ => self.cpp_type_of(system, nodes, w, a),
        }
    }

    fn unbuiltin(&mut self, system: &mut System, s: &Name) -> Result<Name, Fault> {
        match gnu::library(s.get()) {
            Some(w) => {
                if let Some(n) = Name::from(w) {
                    if self.cpp && self.decls.find(system, &n)?.is_none() {
                        let mangled: &[&[u8]] = match w {
                            b"strlen" => &[b"cxx/_Z6strlenPKc"],
                            b"memcmp" => &[b"cxx/_Z6memcmpPKvS0_j", b"cxx/_Z6memcmpPKvS0_m"],
                            b"memcpy" => &[b"cxx/_Z6memcpyPvPKvj", b"cxx/_Z6memcpyPvPKvm"],
                            b"memmove" => &[b"cxx/_Z7memmovePvPKvj", b"cxx/_Z7memmovePvPKvm"],
                            b"memset" => &[b"cxx/_Z6memsetPvij", b"cxx/_Z6memsetPvim"],
                            b"abort" => &[b"cxx/_Z5abortv"],
                            _ => &[],
                        };
                        let mut k = 0;
                        while k < mangled.len() {
                            if let Some(mn) = Name::from(mangled[k])
                                && self.decls.find(system, &mn)?.is_some()
                            {
                                return Ok(mn);
                            }
                            k += 1;
                        }
                    }
                    return Ok(n);
                }
                Ok(*s)
            }
            None => Ok(*s),
        }
    }

    fn unwrap_const_if(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut index: u32,
    ) -> Result<u32, Fault> {
        let mut depth = 0;
        while depth < 16 && is_head(system, nodes, index, b"if")? {
            let a = child(system, nodes, index, 1)?;
            let b = next(system, nodes, a)?;
            let c = next(system, nodes, b)?;
            match self.constant_value(system, nodes, a)? {
                Some(cv) => {
                    index = if cv != 0 { b } else { c };
                    depth += 1;
                }
                None => break,
            }
        }
        Ok(index)
    }

    pub(crate) fn wide_element(&self, kind: &[u8]) -> u32 {
        match kind {
            b"wide" => {
                if self.types.target.short_wchar {
                    U16
                } else {
                    I32
                }
            }
            b"utf16" => U16,
            _ => U32,
        }
    }

    fn wide_string(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        text_node: u32,
        elem: u32,
    ) -> Result<(), Fault> {
        let mut raw = [0u8; 4096];
        let n = match bytes(system, nodes, text_node, &mut raw)? {
            Some(n) => n,
            None => return Err(self.uncovered(&[b"this wide string literal"])),
        };
        let mut cps = [0u32; 4096];
        let len = decode_utf8_codepoints(&raw[..n], &mut cps);
        self.strings += 1;
        let mut name = Text::new();
        name.put(b"str.");
        name.number(self.strings as i64);
        self.w(system, name.get())?;
        self.deferred += 1;
        self.w(system, b"(def ^{:static true, :private true} ")?;
        self.w(system, name.get())?;
        self.w(system, b" (array ")?;
        self.spell(system, elem)?;
        self.w(system, b" ")?;
        self.number(system, len as i128 + 1)?;
        self.w(system, b") (make (array ")?;
        self.spell(system, elem)?;
        self.w(system, b" ")?;
        self.number(system, len as i128 + 1)?;
        self.w(system, b")")?;
        let mut i = 0;
        while i < len {
            self.w(system, b" ")?;
            self.literal(system, elem, cps[i] as i128)?;
            i += 1;
        }
        self.w(system, b" ")?;
        self.literal(system, elem, 0)?;
        self.w(system, b"))\n")?;
        self.deferred -= 1;
        Ok(())
    }

    fn wide_string_initializer(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        text_node: u32,
        ty: u32,
    ) -> Result<(), Fault> {
        let t = self.types.get(ty);
        let e = self.types.get(t.inner);
        if e.kind != Kind::Int || (e.size != 2 && e.size != 4) {
            return Err(self.uncovered(&[b"a wide string initializing an incompatible array"]));
        }
        let mut raw = [0u8; 4096];
        let n = match bytes(system, nodes, text_node, &mut raw)? {
            Some(n) => n,
            None => 0,
        };
        let mut cps = [0u32; 4096];
        let k = decode_utf8_codepoints(&raw[..n], &mut cps);
        if k as u64 > t.length {
            return Err(self.uncovered(&[b"a string longer than its array"]));
        }
        self.w(system, b"(make ")?;
        self.spell(system, ty)?;
        let mut i = 0;
        while i < k {
            self.w(system, b" ")?;
            self.literal(system, t.inner, cps[i] as i128)?;
            i += 1;
        }
        while (i as u64) < t.length {
            self.w(system, b" ")?;
            self.literal(system, t.inner, 0)?;
            i += 1;
        }
        self.w(system, b")")
    }

    pub(crate) fn wide_string_len(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        text_node: u32,
    ) -> Result<u64, Fault> {
        let mut raw = [0u8; 4096];
        let n = match bytes(system, nodes, text_node, &mut raw)? {
            Some(n) => n,
            None => return Ok(get(system, nodes, text_node)?.text_length),
        };
        let mut cps = [0u32; 4096];
        Ok(decode_utf8_codepoints(&raw[..n], &mut cps) as u64)
    }
}

fn comparison(h: &[u8]) -> bool {
    cap_common::lisp::forms::group(h) == Some(&b"compare"[..])
}

fn decode_hex_float(raw: &[u8], out: &mut Text) -> bool {
    if raw.len() < 4 || raw[0] != b'0' || (raw[1] != b'x' && raw[1] != b'X') {
        return false;
    }
    let mut i = 2;
    let mut mantissa: u64 = 0;
    let mut seen_dot = false;
    let mut frac_bits: i32 = 0;
    let mut digits = 0u32;
    while i < raw.len() && raw[i] != b'p' && raw[i] != b'P' {
        let b = raw[i];
        if b == b'.' {
            if seen_dot {
                return false;
            }
            seen_dot = true;
            i += 1;
            continue;
        }
        let d = if b >= b'0' && b <= b'9' {
            (b - b'0') as u64
        } else if b >= b'a' && b <= b'f' {
            (b - b'a' + 10) as u64
        } else if b >= b'A' && b <= b'F' {
            (b - b'A' + 10) as u64
        } else {
            return false;
        };
        digits += 1;
        if mantissa <= (u64::MAX >> 4) {
            mantissa = (mantissa << 4) | d;
            if seen_dot {
                frac_bits += 4;
            }
        } else if !seen_dot {
            frac_bits -= 4;
        }
        i += 1;
    }
    if digits == 0 || i >= raw.len() || (raw[i] != b'p' && raw[i] != b'P') {
        return false;
    }
    i += 1;
    let mut exp_neg = false;
    if i < raw.len() && (raw[i] == b'+' || raw[i] == b'-') {
        exp_neg = raw[i] == b'-';
        i += 1;
    }
    let mut exp_val: i32 = 0;
    let mut exp_digits = 0u32;
    while i < raw.len() && raw[i].is_ascii_digit() {
        exp_digits += 1;
        if exp_val < 100000 {
            exp_val = exp_val * 10 + (raw[i] - b'0') as i32;
        }
        i += 1;
    }
    if exp_digits == 0 {
        return false;
    }
    let mut exp2 = if exp_neg { -exp_val } else { exp_val } - frac_bits;
    if mantissa == 0 || exp2 < -1100 {
        out.put(b"0.0");
        return true;
    }
    if exp2 > 1100 {
        return false;
    }
    const HI_LIM: u128 = 100_000_000_000_000_000_000_000_000_000_000_000;
    const LO_LIM: u128 = 10_000_000_000_000_000_000_000_000_000_000_000;
    let mut sig: u128 = mantissa as u128;
    let mut exp10: i32 = 0;
    while exp2 > 0 {
        if sig >= HI_LIM {
            sig = (sig + 5) / 10;
            exp10 += 1;
        }
        sig <<= 1;
        exp2 -= 1;
    }
    while exp2 < 0 {
        if ((sig & 1) != 0 && sig < LO_LIM) || sig < LO_LIM / 10 {
            sig *= 10;
            exp10 -= 1;
        }
        if (sig & 1) == 0 {
            sig >>= 1;
        } else {
            sig = (sig + 1) >> 1;
        }
        exp2 += 1;
    }
    const MAX_SIG: u128 = 1_000_000_000_000_000_000;
    while sig >= MAX_SIG {
        sig = (sig + 5) / 10;
        exp10 += 1;
    }
    while sig >= 10 {
        let rem = sig % 10;
        if rem != 0 {
            break;
        }
        sig /= 10;
        exp10 += 1;
    }
    let mut digits = [b'0'; 24];
    let mut start = 24usize;
    let mut tmp = sig;
    while tmp > 0 {
        start -= 1;
        digits[start] = b'0' + (tmp % 10) as u8;
        tmp /= 10;
    }
    let dlen = 24 - start;
    if dlen == 0 {
        out.put(b"0.0");
        return true;
    }
    let ds = &digits[start..24];
    let sci_exp = exp10 + (dlen as i32) - 1;
    if sci_exp >= 18 || sci_exp < -6 {
        let first = [ds[0]];
        out.put(&first);
        out.put(b".");
        if dlen > 1 {
            out.put(&ds[1..dlen]);
        } else {
            out.put(b"0");
        }
        out.put(b"e");
        out.number(sci_exp as i64);
        return true;
    }
    let int_digits = sci_exp + 1;
    if int_digits <= 0 {
        out.put(b"0.");
        let mut z = 0i32;
        while z < -int_digits {
            out.put(b"0");
            z += 1;
        }
        out.put(ds);
    } else if (int_digits as usize) >= dlen {
        out.put(ds);
        let mut z = dlen;
        while z < int_digits as usize {
            out.put(b"0");
            z += 1;
        }
        out.put(b".0");
    } else {
        let split = int_digits as usize;
        out.put(&ds[..split]);
        out.put(b".");
        out.put(&ds[split..dlen]);
    }
    true
}

fn decode_utf8_codepoints(raw: &[u8], out: &mut [u32]) -> usize {
    let mut i = 0;
    let mut k = 0;
    while i < raw.len() && k < out.len() {
        let b0 = raw[i];
        let (cp, step) = if b0 < 0x80 {
            (b0 as u32, 1)
        } else if (b0 & 0xE0) == 0xC0 && i + 1 < raw.len() {
            (
                (((b0 & 0x1F) as u32) << 6) | ((raw[i + 1] & 0x3F) as u32),
                2,
            )
        } else if (b0 & 0xF0) == 0xE0 && i + 2 < raw.len() {
            (
                (((b0 & 0x0F) as u32) << 12)
                    | (((raw[i + 1] & 0x3F) as u32) << 6)
                    | ((raw[i + 2] & 0x3F) as u32),
                3,
            )
        } else if (b0 & 0xF8) == 0xF0 && i + 3 < raw.len() {
            (
                (((b0 & 0x07) as u32) << 18)
                    | (((raw[i + 1] & 0x3F) as u32) << 12)
                    | (((raw[i + 2] & 0x3F) as u32) << 6)
                    | ((raw[i + 3] & 0x3F) as u32),
                4,
            )
        } else {
            (b0 as u32, 1)
        };
        out[k] = cp;
        k += 1;
        i += step;
    }
    k
}

fn effectful(h: &[u8]) -> bool {
    match h {
        b"set!" | b"set-op!" | b"pre-inc" | b"post-inc" | b"pre-dec" | b"post-dec" | b"call"
        | b"asm" | b"va-arg" | b"throw" | b"rethrow" | b"co-await" | b"co-yield" | b"co-return"
        | b"coro-resume" | b"coro-destroy" | b"coro-suspend" => true,
        _ => false,
    }
}

fn logical(h: &[u8]) -> bool {
    match h {
        b"and-then" | b"or-else" => true,
        _ => false,
    }
}

fn unsupported_call(_name: &[u8]) -> Option<&'static [u8]> {
    None
}

fn vla_type_length(system: &mut System, nodes: &mut Nodes, mut t: u32) -> Result<u32, Fault> {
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
