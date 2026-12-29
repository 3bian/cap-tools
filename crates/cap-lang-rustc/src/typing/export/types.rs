// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::text::text_buf::TextBuf;

use crate::problem::Problem;
use crate::typing::{NAME, Typing};

impl Typing {
    pub(super) fn bound_item_rust(&mut self, at: u32) -> Result<(), Problem> {
        if self.node(at)?.kind != Kind::List {
            return self.rust_type(at);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(at, &mut h)?;
        if &h[..hl] == b"hrtb" || &h[..hl] == b"instance" || &h[..hl] == b"assoc-type" {
            return self.rust_type(at);
        }
        if hl > 0 && h[0] == b'?' {
            self.write(&h[..hl])?;
            return Ok(());
        }
        let tr = self.child(at, 0)?;
        self.rust_type(tr)?;
        let arg0 = self.next(tr)?;
        if arg0 == NO_NODE {
            return Ok(());
        }
        if self.node(arg0)?.kind == Kind::List
            && self.node(arg0)?.bracket == cap_common::lisp::node::Bracket::Square
        {
            self.write(b"(")?;
            let mut p = self.node(arg0)?.first;
            let mut first = true;
            while p != NO_NODE {
                if !first {
                    self.write(b", ")?;
                }
                first = false;
                self.rust_type(p)?;
                p = self.next(p)?;
            }
            self.write(b")")?;
            let ret = self.next(arg0)?;
            if ret != NO_NODE {
                self.result_type(ret)?;
            }
            return Ok(());
        }
        self.write(b"<")?;
        let mut arg = arg0;
        let mut k = 0;
        while arg != NO_NODE {
            if k > 0 {
                self.write(b", ")?;
            }
            if self.is_map(arg)? {
                let mut e = self.node(arg)?.first;
                let mut j = 0;
                while e != NO_NODE {
                    let v = self.next(e)?;
                    let mut kw = [0u8; NAME];
                    let kl = self.word(e, &mut kw)?;
                    if j > 0 {
                        self.write(b", ")?;
                    }
                    let start = if kl > 0 && kw[0] == b':' { 1 } else { 0 };
                    self.write(&kw[start..kl])?;
                    self.write(b" = ")?;
                    self.rust_type(v)?;
                    e = self.next(v)?;
                    j += 1;
                }
            } else {
                self.rust_type(arg)?;
            }
            arg = self.next(arg)?;
            k += 1;
        }
        self.write(b">")
    }

    pub(super) fn instance_type(&mut self, name: &[u8], bare: bool) -> Result<bool, Problem> {
        let mut spelled = [0u8; NAME];
        let mut w = TextBuf::new(&mut spelled);
        if !crate::instance::demangle(name, false, &mut w) {
            return Ok(false);
        }
        let mut l = w.len();
        if bare {
            let mut k = 0;
            while k < l && spelled[k] != b'<' {
                k += 1;
            }
            l = k;
        }
        self.write(&spelled[..l])?;
        Ok(true)
    }

    pub(super) fn is_own(&mut self, index: u32) -> Result<bool, Problem> {
        if self.node(index)?.kind != Kind::List {
            return Ok(false);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(index, &mut h)?;
        Ok(&h[..hl] == b"own")
    }

    pub(super) fn owned_type(&mut self, index: u32) -> Result<(), Problem> {
        if self.is_own(index)? {
            self.write(b"*mut ")?;
            let a = self.child(index, 1)?;
            return self.rust_type(a);
        }
        self.value_type(index)
    }

    pub(super) fn region_tick(&mut self, lease: u32) -> Result<(), Problem> {
        let mut at = self.node(lease)?.first;
        while at != NO_NODE {
            if self.is(at, b":region")? {
                let r = self.next(at)?;
                self.write(b"'")?;
                self.copy(r)?;
                self.write(b" ")?;
                return Ok(());
            }
            at = self.next(at)?;
        }
        Ok(())
    }

    pub(super) fn rust_type(&mut self, index: u32) -> Result<(), Problem> {
        let n = self.node(index)?;
        if n.kind != Kind::List {
            let mut t = [0u8; NAME];
            let l = self.word(index, &mut t)?;
            return match &t[..l] {
                b"char8" => self.write(b"u8"),
                b"char16" => self.write(b"u16"),
                b"char32" => self.write(b"char"),
                b"f128" => self.write(b"f64"),
                b"ptraddr" => self.write(b"usize"),
                b"nullptr-t" => self.write(b"*const ()"),
                b"str" => self.write(b"&str"),
                b"unit" => self.write(b"()"),
                b"never" => self.write(b"!"),
                _ => {
                    if self.instance_type(&t[..l], false)? {
                        return Ok(());
                    }
                    self.path_text(&t[..l])
                }
            };
        }
        let mut h = [0u8; NAME];
        let hl = self.head(index, &mut h)?;
        let a = self.child(index, 1)?;
        let b = self.next(a)?;
        match &h[..hl] {
            b"lease" => {
                let write = self.is(a, b"write")?;
                self.write(b"&")?;
                self.region_tick(index)?;
                if write {
                    self.write(b"mut ")?;
                }
                self.rust_type(b)
            }
            b"str" => {
                self.write(b"&")?;
                self.region_tick(index)?;
                self.write(b"str")
            }
            b"slice" | b"slice-mut" => {
                self.write(b"&")?;
                self.region_tick(index)?;
                if &h[..hl] == b"slice-mut" {
                    self.write(b"mut ")?;
                }
                self.write(b"[")?;
                self.rust_type(a)?;
                self.write(b"]")
            }
            b"array" => {
                self.write(b"[")?;
                self.rust_type(a)?;
                self.write(b"; ")?;
                self.expression_rust(b)?;
                self.write(b"]")
            }
            b"tuple" => {
                self.write(b"(")?;
                let mut at = a;
                let mut k = 0;
                while at != NO_NODE {
                    if k > 0 {
                        self.write(b", ")?;
                    }
                    self.rust_type(at)?;
                    at = self.next(at)?;
                    k += 1;
                }
                if k == 1 {
                    self.write(b",")?;
                }
                self.write(b")")
            }
            b"option" => {
                self.write(b"Option<")?;
                self.rust_type(a)?;
                self.write(b">")
            }
            b"result" => {
                self.write(b"Result<")?;
                self.rust_type(a)?;
                self.write(b", ")?;
                self.rust_type(b)?;
                self.write(b">")
            }
            b"ptr" => {
                self.write(b"*const ")?;
                self.rust_type(a)
            }
            b"atom" => self.atom_type_rust(index),
            b"dyn" => {
                self.write(b"dyn ")?;
                self.trait_bounds_tail(a)
            }
            b"impl-trait" => {
                self.write(b"impl ")?;
                self.trait_bounds_tail(a)
            }
            b"hrtb" => {
                self.write(b"for<")?;
                let mut r = self.node(a)?.first;
                let mut first_r = true;
                while r != NO_NODE {
                    if !first_r {
                        self.write(b", ")?;
                    }
                    first_r = false;
                    self.write(b"'")?;
                    self.copy(r)?;
                    r = self.next(r)?;
                }
                self.write(b"> ")?;
                self.bound_item_rust(b)
            }
            b"assoc-type" => {
                let tr = b;
                let item = self.next(tr)?;
                if self.is(tr, b"_")? {
                    self.rust_type(a)?;
                    self.write(b"::")?;
                    self.copy(item)
                } else {
                    self.write(b"<")?;
                    self.rust_type(a)?;
                    self.write(b" as ")?;
                    self.rust_type(tr)?;
                    self.write(b">::")?;
                    self.copy(item)
                }
            }
            b"type-param" | b"const-param" | b"const-param-ref" => self.copy(a),
            b"pinned" => {
                self.write(b"core::pin::Pin<")?;
                self.rust_type(a)?;
                self.write(b">")
            }
            b"shared" => {
                self.write(b"std::sync::Arc<")?;
                self.rust_type(a)?;
                self.write(b">")
            }
            b"weak" => {
                self.write(b"std::sync::Weak<")?;
                self.rust_type(a)?;
                self.write(b">")
            }
            b"cell" => {
                self.write(b"core::cell::UnsafeCell<")?;
                self.rust_type(a)?;
                self.write(b">")
            }
            b"uninit" => {
                self.write(b"core::mem::MaybeUninit<")?;
                self.rust_type(a)?;
                self.write(b">")
            }
            b"volatile" => self.rust_type(a),
            b"zst" => self.write(b"()"),
            b"cstr" => {
                self.write(b"&")?;
                self.region_tick(index)?;
                self.write(b"core::ffi::CStr")
            }
            b"opaque" => self.write(b"core::ffi::c_void"),
            b"future" => {
                self.write(b"impl core::future::Future<Output = ")?;
                self.rust_type(a)?;
                self.write(b">")
            }
            b"generator" => {
                self.write(b"impl core::ops::Coroutine<Yield = ")?;
                self.rust_type(a)?;
                self.write(b", Return = ")?;
                self.rust_type(b)?;
                self.write(b">")
            }
            b"closure" => {
                let attrs = self.next(b)?;
                let kind_kw = if attrs != NO_NODE && self.is_map(attrs)? {
                    self.map_value(attrs, b":kind")?
                } else {
                    NO_NODE
                };
                let tr: &[u8] = if kind_kw != NO_NODE {
                    let mut kw = [0u8; NAME];
                    let kl = self.word(kind_kw, &mut kw)?;
                    match &kw[..kl] {
                        b":fn-mut" => b"impl FnMut(",
                        b":fn-once" => b"impl FnOnce(",
                        _ => b"impl Fn(",
                    }
                } else {
                    b"impl Fn("
                };
                self.write(tr)?;
                let mut at = self.node(a)?.first;
                let mut first = true;
                while at != NO_NODE {
                    if !first {
                        self.write(b", ")?;
                    }
                    first = false;
                    self.rust_type(at)?;
                    at = self.next(at)?;
                }
                self.write(b")")?;
                self.result_type(b)
            }
            b"own" => {
                self.write(b"*mut ")?;
                self.rust_type(a)?;
                self.outside(&[
                    b"an owner in a local or inside another type has no base Rust spelling (`cap::own` names only parameters, results and fields)",
                ]);
                Ok(())
            }
            b"fn" => {
                self.write(b"fn(")?;
                let mut at = self.node(a)?.first;
                let mut first = true;
                while at != NO_NODE {
                    if !first {
                        self.write(b", ")?;
                    }
                    first = false;
                    self.rust_type(at)?;
                    at = self.next(at)?;
                }
                self.write(b")")?;
                self.result_type(b)
            }
            b"instance" => {
                let mut t = [0u8; NAME];
                let l = self.word(a, &mut t)?;
                self.path_text(&t[..l])?;
                let mut at = b;
                let mut first = true;
                while at != NO_NODE {
                    self.write(if first { b"<" } else { b", " })?;
                    first = false;
                    if self.is(at, b":region")? {
                        let v = self.next(at)?;
                        let mut r = [0u8; NAME];
                        let rl = self.word(v, &mut r)?;
                        self.write(b"'")?;
                        self.write(&r[..rl])?;
                        at = self.next(v)?;
                    } else if self.node(at)?.kind == Kind::Integer
                        || self.node(at)?.kind == Kind::Boolean
                    {
                        self.copy(at)?;
                        at = self.next(at)?;
                    } else {
                        self.rust_type(at)?;
                        at = self.next(at)?;
                    }
                }
                if !first {
                    self.write(b">")?;
                }
                Ok(())
            }
            _ if self.region_pairs(a)? => {
                self.path_text(&h[..hl])?;
                let mut at = a;
                let mut first = true;
                while at != NO_NODE {
                    let v = self.next(at)?;
                    self.write(if first { b"<'" } else { b", '" })?;
                    first = false;
                    if self.is(at, b":region")? {
                        let mut r = [0u8; NAME];
                        let rl = self.word(v, &mut r)?;
                        self.write(&r[..rl])?;
                    } else {
                        self.write(b"_")?;
                    }
                    at = self.next(v)?;
                }
                self.write(b">")
            }
            _ => {
                self.write(b"/* ")?;
                self.copy(index)?;
                self.write(b" */ ()")?;
                self.outside(&[
                    b"the type `",
                    &h[..hl],
                    b"` is not expressible in base Rust",
                ]);
                Ok(())
            }
        }
    }

    fn trait_bounds_tail(&mut self, first_arg: u32) -> Result<(), Problem> {
        let mut at = first_arg;
        let mut first = true;
        while at != NO_NODE {
            if self.is(at, b"+")? {
                at = self.next(at)?;
                continue;
            }
            if !first {
                self.write(b" + ")?;
            }
            first = false;
            if self.is(at, b":region")? {
                let r = self.next(at)?;
                self.write(b"'")?;
                self.copy(r)?;
                at = self.next(r)?;
            } else if self.is(at, b":use")? {
                let list = self.next(at)?;
                self.write(b"use<")?;
                let mut u = self.node(list)?.first;
                let mut uf = true;
                while u != NO_NODE {
                    if !uf {
                        self.write(b", ")?;
                    }
                    uf = false;
                    let mut uw = [0u8; NAME];
                    let ul = self.word(u, &mut uw)?;
                    if ul > 0 && uw[0] == b'\'' {
                        self.write(&uw[..ul])?;
                    } else if self.is(u, b":region")? {
                        let rv = self.next(u)?;
                        self.write(b"'")?;
                        self.copy(rv)?;
                        u = rv;
                    } else if ul > 0 && uw[0].is_ascii_lowercase() && !self.is(u, b"Self")? {
                        self.write(b"'")?;
                        self.write(&uw[..ul])?;
                    } else {
                        self.write(&uw[..ul])?;
                    }
                    u = self.next(u)?;
                }
                self.write(b">")?;
                at = self.next(list)?;
            } else {
                self.bound_item_rust(at)?;
                at = self.next(at)?;
            }
        }
        Ok(())
    }

    pub(super) fn value_type(&mut self, index: u32) -> Result<(), Problem> {
        self.rust_type(index)
    }
}
