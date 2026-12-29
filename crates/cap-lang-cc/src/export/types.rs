// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_infer::text::{Name, Text};

use crate::typing::fault::Fault;
use crate::typing::source::{child, first, head, is_head, is_map, literal, lookup, next, symbol};

use super::forms::{name_at, parameter_number, text_of};
use super::kept::Kept;
use super::{Export, PROTOTYPES};

impl Export {
    pub fn declare(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        declarator: &Text,
    ) -> Result<(), Fault> {
        self.deeper()?;
        let armed = self.pending != 0;
        if armed {
            self.qualify = self.pending;
            self.pending = 0;
            self.level = 0;
        }
        let constant = self.level < 32 && self.qualify & (1 << self.level) != 0;
        let r = if constant
            && !is_head(system, nodes, index, b"ptr")?
            && !is_head(system, nodes, index, b"sealed")?
            && !is_head(system, nodes, index, b"array")?
            && !is_head(system, nodes, index, b"fn")?
        {
            let mut d = Text::new();
            d.put(b"const");
            if declarator.length > 0 {
                d.put(b" ");
                d.put(declarator.get());
            }
            self.declare_node(system, nodes, index, &d)
        } else {
            self.declare_node(system, nodes, index, declarator)
        };
        if armed {
            self.qualify = 0;
        }
        self.depth -= 1;
        r
    }

    pub fn parameter_list(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut p: u32,
        d: &mut Text,
    ) -> Result<usize, Fault> {
        let mut i = 0;
        while p != NO_NODE {
            let t = next(system, nodes, p)?;
            if i > 0 {
                d.put(b", ");
            }
            let pname = match symbol(system, nodes, p)? {
                Some(s) => s,
                None => return Err(self.uncovered(&[b"a parameter without a name"])),
            };
            let mut pd = Text::new();
            if !(self.cpp && pname.is(b"_")) {
                let pc = self.cname(&pname)?;
                pd.put(pc.get());
                if self.cpp
                    && (is_head(system, nodes, t, b"lease")? || is_head(system, nodes, t, b"rref")?)
                {
                    self.cpp_lease(pname);
                }
            }
            let saved = self.capture_start();
            let map = next(system, nodes, t)?;
            self.pending = self.const_mask(system, nodes, map, b":cpp/const")?;
            let r = self.declare(system, nodes, t, &pd);
            self.pending = 0;
            let range = self.capture_end(saved);
            r?;
            d.put(&self.arena[range.0..range.1]);
            self.arena_length = range.0;
            self.cpp_default_argument(system, nodes, map, d)?;
            let mut after = next(system, nodes, t)?;
            if is_map(system, nodes, after)? {
                after = next(system, nodes, after)?;
            }
            p = after;
            i += 1;
        }
        Ok(i)
    }

    fn access_attributes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        params: u32,
    ) -> Result<(), Fault> {
        let mut p = first(system, nodes, params)?;
        let mut i = 1;
        while p != NO_NODE {
            let t = next(system, nodes, p)?;
            let mut after = next(system, nodes, t)?;
            if is_map(system, nodes, after)? {
                let by = lookup(system, nodes, after, b":counted-by")?;
                if by != NO_NODE {
                    let mut size = 0;
                    let mut one = false;
                    if let Some(n) = symbol(system, nodes, by)? {
                        size = parameter_number(system, nodes, params, &n)?;
                    } else {
                        one = literal(system, nodes, by)? == Some(1);
                    }
                    if size > 0 || one {
                        let ro = is_head(system, nodes, t, b"slice")?;
                        let mut attr = Text::new();
                        attr.put(if ro {
                            b" __attribute__((access(read_only, "
                        } else {
                            b" __attribute__((access(read_write, "
                        });
                        attr.number(i);
                        if size > 0 {
                            attr.put(b", ");
                            attr.number(size);
                        }
                        attr.put(b")))");
                        self.w(system, attr.get())?;
                    }
                }
                after = next(system, nodes, after)?;
            }
            p = after;
            i += 1;
        }
        Ok(())
    }

    pub(super) fn attributes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
        before: bool,
    ) -> Result<bool, Fault> {
        if map == NO_NODE {
            return Ok(false);
        }
        let mut k = first(system, nodes, map)?;
        let mut open = false;
        while k != NO_NODE {
            let v = next(system, nodes, k)?;
            let key = match symbol(system, nodes, k)? {
                Some(s) => s,
                None => Name::new(),
            };
            let kw = key.get();
            if before {
                if kw == b":private" {
                    self.w(system, b"static ")?;
                }
                if kw == b":cpp/inline" {
                    self.w(system, b"inline ")?;
                }
                if kw == b":const"
                    && self.cpp
                    && lookup(system, nodes, map, b":cpp/constexpr")? == NO_NODE
                {
                    self.w(system, b"constexpr ")?;
                }
                if kw == b":cpp/constexpr" {
                    let mut b = [0u8; 16];
                    if let Some(len) = crate::typing::source::bytes(system, nodes, v, &mut b)? {
                        self.w(system, &b[..len])?;
                        self.w(system, b" ")?;
                    }
                }
            } else {
                let mut piece = Text::new();
                match kw {
                    b":inline" => {
                        if let Some(s) = symbol(system, nodes, v)? {
                            piece.put(if s.is(b":always") {
                                b"always_inline"
                            } else {
                                b"noinline"
                            });
                        }
                    }
                    b":used" | b":weak" | b":naked" | b":noreturn" | b":cold" | b":hot" => {
                        piece.put(&kw[1..])
                    }
                    b":section" | b":alias" | b":align" => {
                        piece.put(if kw == b":align" {
                            b"aligned"
                        } else {
                            &kw[1..]
                        });
                        piece.put(b"(");
                    }
                    b":compartment" => piece.put(b"cheri_compartment("),
                    b":entry" => {}
                    b":static" | b":private" | b":const" | b":abi" | b":reads" | b":writes"
                    | b":retains" | b":frees" | b":returns" | b":result-size"
                    | b":zero-terminated" | b":nullable" | b":variadic" | b":repr"
                    | b":noexcept" | b":async" | b":gen" | b":unsafe" | b":allocates"
                    | b":acquires" | b":releases" | b":destructor" | b":allow" | b":doc"
                    | b":regions" | b":derive" | b":cfg" | b":must_use" => {}
                    _ if kw.starts_with(b":cpp/") || kw.starts_with(b":rust/") => {}
                    _ => return Err(self.uncovered(&[b"attribute `", kw, b"`"])),
                }
                if piece.length > 0 {
                    self.w(system, if open { b", " } else { b" __attribute__((" })?;
                    open = true;
                    self.w(system, piece.get())?;
                    if piece.get()[piece.length - 1] == b'(' {
                        self.raw(system, nodes, v)?;
                        self.w(system, b")")?;
                    }
                }
            }
            k = next(system, nodes, v)?;
        }
        if open {
            self.w(system, b"))")?;
        }
        Ok(open)
    }

    fn declare_node(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        declarator: &Text,
    ) -> Result<(), Fault> {
        if self.cpp_declare(system, nodes, index, declarator)? {
            return Ok(());
        }
        if let Some(s) = symbol(system, nodes, index)? {
            let w = s.get();
            if let Some(b) = self.base(w) {
                self.w(system, b)?;
            } else if w == b"str" {
                self.w(system, b"cap_str")?;
            } else if w == b"_" {
                self.w(system, b"unsigned char")?;
            } else if let Some((keyword, tag)) = self.c_type_name(&s)? {
                if !(self.cpp && (tag.get().contains(&b'<') || keyword == b"enum")) {
                    self.w(system, keyword)?;
                    self.w(system, b" ")?;
                }
                self.w(system, tag.get())?;
            } else {
                return Err(self.uncovered(&[b"type `", w, b"`"]));
            }
            if declarator.length > 0 {
                self.w(system, b" ")?;
                self.w(system, declarator.get())?;
            }
            return Ok(());
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Err(self.uncovered(&[b"a type that is not a name or a list"])),
        };
        let a = child(system, nodes, index, 1)?;
        let mut d = Text::new();
        match h.get() {
            b"ptr" | b"sealed" => {
                let inner_kind = head(system, nodes, a)?;
                let wrap = match inner_kind {
                    Some(k) => k.is(b"array") || k.is(b"vla") || k.is(b"fn"),
                    None => false,
                };
                d.put(if wrap { b"(*" } else { b"*" });
                if self.level < 32 && self.qualify & (1 << self.level) != 0 {
                    d.put(if declarator.length > 0 {
                        b"const "
                    } else {
                        b"const"
                    });
                }
                d.put(declarator.get());
                if wrap {
                    d.put(b")");
                }
                self.level += 1;
                let r = self.declare(system, nodes, a, &d);
                self.level -= 1;
                r
            }
            b"own" | b"lease" if !self.cpp => {
                let (attribute, to): (&[u8], u32) = if h.is(b"own") {
                    (b"* CAP_OWN ", a)
                } else {
                    let mode = symbol(system, nodes, a)?;
                    let attribute: &[u8] = match mode {
                        Some(m) if m.is(b"read") => b"* CAP_LEASE_READ ",
                        Some(m) if m.is(b"write") => b"* CAP_LEASE_WRITE ",
                        _ => return Err(self.uncovered(&[b"a lease that is not read or write"])),
                    };
                    (attribute, next(system, nodes, a)?)
                };
                let inner_kind = head(system, nodes, to)?;
                let wrap = match inner_kind {
                    Some(k) => k.is(b"array") || k.is(b"vla") || k.is(b"fn"),
                    None => false,
                };
                if wrap {
                    d.put(b"(");
                    d.put(attribute);
                    d.put(declarator.get());
                    d.put(b")");
                } else {
                    d.put(attribute);
                    d.put(declarator.get());
                }
                self.declare(system, nodes, to, &d)
            }
            b"atom" if !self.cpp => {
                d.put(b"_Atomic");
                if declarator.length > 0 {
                    d.put(b" ");
                    d.put(declarator.get());
                }
                self.declare(system, nodes, a, &d)
            }
            b"complex" | b"imaginary" => {
                d.put(if h.is(b"complex") {
                    b"_Complex"
                } else {
                    b"_Imaginary"
                });
                if declarator.length > 0 {
                    d.put(b" ");
                    d.put(declarator.get());
                }
                self.declare(system, nodes, a, &d)
            }
            b"vla" => {
                d.put(declarator.get());
                d.put(b"[");
                let n = next(system, nodes, a)?;
                if n != NO_NODE {
                    let saved = self.capture_start();
                    let r = self.expression(system, nodes, n);
                    let range = self.capture_end(saved);
                    r?;
                    d.put(&self.arena[range.0..range.1]);
                    self.arena_length = range.0;
                }
                d.put(b"]");
                self.declare(system, nodes, a, &d)
            }
            b"fam" => {
                d.put(declarator.get());
                d.put(b"[]");
                self.declare(system, nodes, a, &d)
            }
            b"jmp-buf" | b"va-list" => {
                self.w(
                    system,
                    if h.is(b"jmp-buf") {
                        b"jmp_buf"
                    } else {
                        b"va_list"
                    },
                )?;
                if declarator.length > 0 {
                    self.w(system, b" ")?;
                    self.w(system, declarator.get())?;
                }
                Ok(())
            }
            b"volatile" => {
                d.put(b"volatile");
                if declarator.length > 0 {
                    d.put(b" ");
                    d.put(declarator.get());
                }
                self.declare(system, nodes, a, &d)
            }
            b"thread-local" => {
                self.w(
                    system,
                    if self.cpp {
                        b"thread_local "
                    } else {
                        b"_Thread_local "
                    },
                )?;
                self.declare(system, nodes, a, declarator)
            }
            b"opaque" => {
                self.w(system, b"void")?;
                if declarator.length > 0 {
                    self.w(system, b" ")?;
                    self.w(system, declarator.get())?;
                }
                Ok(())
            }
            b"closure" if !self.cpp => {
                self.w(system, b"struct { void *env; ")?;
                let params = a;
                let ret = next(system, nodes, params)?;
                let mut fn_decl = Text::new();
                fn_decl.put(b"(*invoke)(void *env");
                let mut p = first(system, nodes, params)?;
                while p != NO_NODE {
                    fn_decl.put(b", ");
                    let saved = self.capture_start();
                    let empty = Text::new();
                    let r = self.declare(system, nodes, p, &empty);
                    let piece = self.capture_end(saved);
                    r?;
                    fn_decl.put(&self.arena[piece.0..piece.1]);
                    self.arena_length = piece.0;
                    p = next(system, nodes, p)?;
                }
                fn_decl.put(b")");
                self.declare(system, nodes, ret, &fn_decl)?;
                self.w(system, b"; }")?;
                if declarator.length > 0 {
                    self.w(system, b" ")?;
                    self.w(system, declarator.get())?;
                }
                Ok(())
            }
            b"array" => {
                d.put(declarator.get());
                d.put(b"[");
                let n = next(system, nodes, a)?;
                if n != NO_NODE && head(system, nodes, n)?.is_some() {
                    let saved = self.capture_start();
                    let r = self.expression(system, nodes, n);
                    let range = self.capture_end(saved);
                    r?;
                    d.put(&self.arena[range.0..range.1]);
                } else if n != NO_NODE {
                    let mut digits = [0u8; 24];
                    let k = text_of(system, nodes, n, &mut digits)?;
                    d.put(&digits[..k]);
                }
                d.put(b"]");
                self.declare(system, nodes, a, &d)
            }
            b"fn" => {
                let qualify = self.qualify;
                let level = self.level;
                self.qualify = 0;
                let r = self.function_value(system, nodes, a, declarator);
                self.qualify = qualify;
                self.level = level;
                r
            }
            b"str" => {
                self.w(system, b"cap_str")?;
                if declarator.length > 0 {
                    self.w(system, b" ")?;
                    self.w(system, declarator.get())?;
                }
                Ok(())
            }
            b"slice" | b"slice-mut" => {
                if self.c_or_cpp_ns {
                    if h.is(b"slice") {
                        d.put(b"const *");
                    } else {
                        d.put(b"*");
                    }
                    d.put(declarator.get());
                    return self.declare(system, nodes, a, &d);
                }
                if h.is(b"slice")
                    && let Some(es) = symbol(system, nodes, a)?
                    && es.is(b"u8")
                {
                    self.w(system, b"cap_str")?;
                } else {
                    self.w(system, b"struct { ")?;
                    if h.is(b"slice") {
                        self.w(system, b"const ")?;
                    }
                    let mut ptr_decl = Text::new();
                    ptr_decl.put(b"*ptr");
                    self.declare(system, nodes, a, &ptr_decl)?;
                    self.w(system, b"; size_t len; }")?;
                }
                if declarator.length > 0 {
                    self.w(system, b" ")?;
                    self.w(system, declarator.get())?;
                }
                Ok(())
            }
            b"option" => {
                self.w(system, b"struct { unsigned char tag; ")?;
                if let Some(es) = symbol(system, nodes, a)?
                    && es.is(b"unit")
                {
                    self.w(system, b"unsigned char value; }")?;
                } else {
                    let mut val_decl = Text::new();
                    val_decl.put(b"value");
                    self.declare(system, nodes, a, &val_decl)?;
                    self.w(system, b"; }")?;
                }
                if declarator.length > 0 {
                    self.w(system, b" ")?;
                    self.w(system, declarator.get())?;
                }
                Ok(())
            }
            b"result" => {
                let err_ty = next(system, nodes, a)?;
                self.w(system, b"struct { unsigned char tag; union { ")?;
                if let Some(es) = symbol(system, nodes, a)?
                    && es.is(b"unit")
                {
                    self.w(system, b"unsigned char ok; ")?;
                } else {
                    let mut ok_decl = Text::new();
                    ok_decl.put(b"ok");
                    self.declare(system, nodes, a, &ok_decl)?;
                    self.w(system, b"; ")?;
                }
                if err_ty != NO_NODE {
                    if let Some(es) = symbol(system, nodes, err_ty)?
                        && es.is(b"unit")
                    {
                        self.w(system, b"unsigned char err; ")?;
                    } else {
                        let mut err_decl = Text::new();
                        err_decl.put(b"err");
                        self.declare(system, nodes, err_ty, &err_decl)?;
                        self.w(system, b"; ")?;
                    }
                }
                self.w(system, b"} u; }")?;
                if declarator.length > 0 {
                    self.w(system, b" ")?;
                    self.w(system, declarator.get())?;
                }
                Ok(())
            }
            b"tuple" => {
                self.w(system, b"struct { ")?;
                let mut elem = a;
                let mut idx: u64 = 0;
                while elem != NO_NODE {
                    let mut fdecl = Text::new();
                    fdecl.put(b"f");
                    let mut nbuf = [0u8; 24];
                    let nl = cap_common::text::number::decimal(idx, &mut nbuf);
                    fdecl.put(&nbuf[..nl]);
                    self.declare(system, nodes, elem, &fdecl)?;
                    self.w(system, b"; ")?;
                    elem = next(system, nodes, elem)?;
                    idx += 1;
                }
                self.w(system, b"}")?;
                if declarator.length > 0 {
                    self.w(system, b" ")?;
                    self.w(system, declarator.get())?;
                }
                Ok(())
            }
            _ => {
                if let Some((keyword, tag)) = self.c_type_name(&h)? {
                    if !(self.cpp && (tag.get().contains(&b'<') || keyword == b"enum")) {
                        self.w(system, keyword)?;
                        self.w(system, b" ")?;
                    }
                    self.w(system, tag.get())?;
                    if declarator.length > 0 {
                        self.w(system, b" ")?;
                        self.w(system, declarator.get())?;
                    }
                    Ok(())
                } else {
                    Err(self.uncovered(&[b"type `", h.get(), b"`"]))
                }
            }
        }
    }

    fn function_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        a: u32,
        declarator: &Text,
    ) -> Result<(), Fault> {
        let mut d = Text::new();
        let params = a;
        let result = next(system, nodes, params)?;
        let (masks, result_mask) = self.take_fn_consts();
        d.put(b"(*");
        d.put(declarator.get());
        d.put(b")(");
        let mut c = first(system, nodes, params)?;
        let mut i = 0;
        while c != NO_NODE {
            if i > 0 {
                d.put(b", ");
            }
            if let Some(s) = symbol(system, nodes, c)?
                && s.is(b"...")
            {
                d.put(b"...");
            } else {
                let saved = self.capture_start();
                let empty = Text::new();
                self.pending = if i < masks.len() { masks[i] } else { 0 };
                let r = self.declare(system, nodes, c, &empty);
                self.pending = 0;
                let piece = self.capture_end(saved);
                r?;
                d.put(&self.arena[piece.0..piece.1]);
                self.arena_length = piece.0;
            }
            i += 1;
            c = next(system, nodes, c)?;
        }
        if i == 0 {
            d.put(b"void");
        }
        d.put(b")");
        if d.full {
            return Err(Fault::new(b"R010", b"a declarator too long"));
        }
        self.pending = result_mask;
        let r = self.declare(system, nodes, result, &d);
        self.pending = 0;
        r
    }

    pub(super) fn prototype(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        foreign: bool,
    ) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let mut part = child(system, nodes, 0, 2)?;
        let mut map = NO_NODE;
        if is_map(system, nodes, part)? {
            map = part;
            part = next(system, nodes, part)?;
        }
        let params = part;
        let result = next(system, nodes, params)?;
        let variadic = map != NO_NODE && lookup(system, nodes, map, b":variadic")? != NO_NODE;
        self.cpp_linkage(system, nodes, &name, map)?;
        if foreign && map != NO_NODE {
            self.w(system, b"/* ")?;
            self.raw(system, nodes, map)?;
            self.w(system, b" */\n")?;
        }
        if map != NO_NODE && !foreign {
            self.attributes(system, nodes, map, true)?;
        }
        let saved = self.capture_start();
        let r = self.signature(system, nodes, &name, params, result, variadic);
        let range = self.capture_end(saved);
        r?;
        let mut copy = [0u8; 1024];
        let n = range.1 - range.0;
        if n > 1024 {
            return Err(Fault::new(b"R010", b"a prototype too long"));
        }
        copy[..n].copy_from_slice(&self.arena[range.0..range.1]);
        if self.prototype_count < PROTOTYPES {
            self.prototypes[self.prototype_count] = Kept {
                name,
                local: Name::new(),
                start: range.0,
                length: n,
            };
            self.prototype_count += 1;
        } else {
            self.arena_length = range.0;
        }
        self.w(system, &copy[..n])?;
        if self.cpp && map != NO_NODE {
            self.cpp_trailing_clause(system, nodes)?;
        }
        if map != NO_NODE {
            self.attributes(system, nodes, map, false)?;
        }
        if !foreign && !self.cpp {
            self.access_attributes(system, nodes, params)?;
        }
        self.w(system, b";\n")
    }

    pub(super) fn signature(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        params: u32,
        result: u32,
        variadic: bool,
    ) -> Result<(), Fault> {
        if self.cpp_signature(system, nodes, name, params, result)? {
            return Ok(());
        }
        let mut d = Text::new();
        let c = self.cname(name)?;
        d.put(c.get());
        d.put(b"(");
        let p = first(system, nodes, params)?;
        let i = self.parameter_list(system, nodes, p, &mut d)?;
        if variadic {
            d.put(if i > 0 { b", ..." } else { b"..." });
        } else if i == 0 {
            d.put(b"void");
        }
        d.put(b")");
        if d.full {
            return Err(Fault::new(b"R010", b"a signature too long"));
        }
        self.pending = self.result_const(system, nodes, params)?;
        let r = self.declare(system, nodes, result, &d);
        self.pending = 0;
        r
    }
}
