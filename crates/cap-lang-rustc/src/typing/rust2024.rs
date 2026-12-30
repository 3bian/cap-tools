// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::system::access::Access;
use cap_common::text::text_buf::TextBuf;

use crate::problem::Problem;
use crate::tys::{TYPE, Ty, UNKNOWN, element, put};

use super::{NAME, Typing, nodes_error};

const CAPTURES: usize = 32;
const MACRO_TEXT: usize = 16384;

#[derive(Clone, Copy)]
struct Capture {
    name: [u8; 64],
    len: usize,
    mutated: bool,
}

impl Typing {
    pub(super) fn async_block_expr(&mut self, index: u32, want: Ty) -> Result<Ty, Problem> {
        let mut at = self.child(index, 1)?;
        self.write(b"(async-block")?;
        if self.is_map(at)? {
            self.write(b" ")?;
            self.copy(at)?;
            at = self.next(at)?;
        }
        let inner_want = if want != UNKNOWN && self.tys.is(&mut self.system, want, b"future") {
            self.tys.element(&mut self.system, want, 1)?
        } else {
            UNKNOWN
        };
        let saved_result = self.result;
        self.result = inner_want;
        self.depth += 1;
        let t = self.body(at, inner_want)?;
        self.depth -= 1;
        self.result = saved_result;
        self.write(b")")?;
        let t = if t == self.integer {
            self.tys.i32_
        } else if t == UNKNOWN {
            self.tys.unit
        } else {
            t
        };
        self.tys.wrap(&mut self.system, b"future", t, b"")
    }

    pub(super) fn await_expr(&mut self, index: u32, want: Ty) -> Result<Ty, Problem> {
        let e = self.child(index, 1)?;
        self.write(b"(await ")?;
        let ft = self.expression(e, UNKNOWN)?;
        self.write(b")")?;
        if ft != UNKNOWN {
            let r = self.resolve(ft)?;
            if self.tys.is(&mut self.system, r, b"future") {
                return self.tys.element(&mut self.system, r, 1);
            }
        }
        Ok(want)
    }

    fn bind_simple_pattern(&mut self, pat: u32, ty: Ty) -> Result<(), Problem> {
        if pat == NO_NODE {
            return Ok(());
        }
        let n = self.node(pat)?;
        if n.kind == Kind::Symbol {
            let mut w = [0u8; NAME];
            let wl = self.word(pat, &mut w)?;
            if wl > 0 && &w[..wl] != b"_" && w[0] != b':' && w[0].is_ascii_lowercase() {
                self.scope
                    .bind(&mut self.system, &mut self.tys, &w[..wl], ty)?;
            }
            return Ok(());
        }
        if n.kind == Kind::List {
            let mut h = [0u8; NAME];
            let hl = self.head(pat, &mut h)?;
            if &h[..hl] == b"mut" || &h[..hl] == b"ref" || &h[..hl] == b"ref-mut" {
                let inner = self.child(pat, 1)?;
                return self.bind_simple_pattern(inner, ty);
            }
            if &h[..hl] == b"Some" {
                let inner_ty = if ty != UNKNOWN && self.tys.is(&mut self.system, ty, b"option") {
                    self.tys.element(&mut self.system, ty, 1)?
                } else {
                    UNKNOWN
                };
                let inner = self.child(pat, 1)?;
                return self.bind_simple_pattern(inner, inner_ty);
            }
            if &h[..hl] == b"Ok" || &h[..hl] == b"Err" {
                let slot = if &h[..hl] == b"Ok" { 1 } else { 2 };
                let inner_ty = if ty != UNKNOWN && self.tys.is(&mut self.system, ty, b"result") {
                    self.tys.element(&mut self.system, ty, slot)?
                } else {
                    UNKNOWN
                };
                let inner = self.child(pat, 1)?;
                return self.bind_simple_pattern(inner, inner_ty);
            }
            let mut at = n.first;
            let mut k = 0;
            while at != NO_NODE {
                let et = if ty != UNKNOWN && self.tys.is(&mut self.system, ty, b"tuple") {
                    self.tys.element(&mut self.system, ty, k + 1)?
                } else {
                    UNKNOWN
                };
                self.bind_simple_pattern(at, et)?;
                at = self.next(at)?;
                k += 1;
            }
        }
        Ok(())
    }

    pub(super) fn builtin_macro_expr(
        &mut self,
        word: &[u8],
        first: u32,
    ) -> Result<Option<Ty>, Problem> {
        if word.len() < 2 || word[word.len() - 1] != b'!' {
            return Ok(None);
        }
        let stem = &word[..word.len() - 1];
        let mut start = 0;
        let mut i = 0;
        while i < stem.len() {
            if stem[i] == b'.' {
                start = i + 1;
            }
            i += 1;
        }
        let name = &stem[start..];
        match name {
            b"include_str" => {
                let t = self.include_str_macro(first)?;
                Ok(Some(t))
            }
            b"concat" => {
                let t = self.concat_macro(first)?;
                Ok(Some(t))
            }
            b"env" => {
                self.write(b"\"\"")?;
                Ok(Some(self.tys.intern(&mut self.system, b"str")?))
            }
            b"file" => {
                let mut f = [0u8; 1024];
                let fl = self.file_name_length;
                f[..fl].copy_from_slice(&self.file_name[..fl]);
                self.string_literal(&f[..fl])?;
                Ok(Some(self.tys.intern(&mut self.system, b"str")?))
            }
            b"line" => {
                self.write(b"(the u32 ")?;
                self.number(self.at.line as u64)?;
                self.write(b")")?;
                Ok(Some(self.tys.intern(&mut self.system, b"u32")?))
            }
            b"column" => {
                self.write(b"(the u32 ")?;
                self.number(self.at.column as u64)?;
                self.write(b")")?;
                Ok(Some(self.tys.intern(&mut self.system, b"u32")?))
            }
            b"stringify" => {
                if first != NO_NODE {
                    self.copy(first)?;
                } else {
                    self.write(b"\"\"")?;
                }
                Ok(Some(self.tys.intern(&mut self.system, b"str")?))
            }
            b"panic" | b"unimplemented" | b"todo" => {
                self.write(b"(panic {:mode :unwind}")?;
                if first != NO_NODE {
                    let mut at = first;
                    while at != NO_NODE {
                        self.write(b" ")?;
                        self.expression(at, UNKNOWN)?;
                        at = self.next(at)?;
                    }
                } else if name == b"unimplemented" || name == b"todo" {
                    self.write(b" \"not yet implemented\"")?;
                } else {
                    self.write(b" \"explicit panic\"")?;
                }
                self.write(b")")?;
                Ok(Some(self.tys.never))
            }
            b"unreachable" => {
                self.write(b"(unreachable)")?;
                Ok(Some(self.tys.never))
            }
            b"assert" | b"debug_assert" => {
                self.write(b"(if (not ")?;
                if first != NO_NODE {
                    let bool_ = self.tys.bool_;
                    self.expression(first, bool_)?;
                } else {
                    self.write(b"false")?;
                }
                self.write(b") (panic {:mode :unwind} \"assertion failed\"))")?;
                Ok(Some(self.tys.unit))
            }
            b"assert_eq" | b"debug_assert_eq" | b"assert_ne" | b"debug_assert_ne" => {
                let is_eq = name == b"assert_eq" || name == b"debug_assert_eq";
                let second = if first == NO_NODE {
                    NO_NODE
                } else {
                    self.next(first)?
                };
                self.write(if is_eq { b"(if (ne " } else { b"(if (eq " })?;
                let a = if first != NO_NODE {
                    self.expression(first, UNKNOWN)?
                } else {
                    UNKNOWN
                };
                self.write(b" ")?;
                if second != NO_NODE {
                    self.expression(second, a)?;
                } else {
                    self.write(b"unit")?;
                }
                self.write(b") (panic {:mode :unwind} \"assertion failed\"))")?;
                Ok(Some(self.tys.unit))
            }
            _ => Ok(None),
        }
    }

    fn concat_macro(&mut self, first: u32) -> Result<Ty, Problem> {
        let mut buf = [0u8; MACRO_TEXT];
        let mut len = 0usize;
        let mut at = first;
        while at != NO_NODE {
            let n = self.node(at)?;
            match n.kind {
                Kind::Text => {
                    let mut i = 0;
                    while i < n.text_length && len < MACRO_TEXT {
                        let b = match self.nodes.value(&mut self.system, &n, i) {
                            Ok(b) => b,
                            Err(e) => return Err(nodes_error(e)),
                        };
                        buf[len] = b;
                        len += 1;
                        i += 1;
                    }
                }
                Kind::Integer | Kind::Decimal | Kind::Boolean => {
                    let mut w = [0u8; NAME];
                    let wl = self.word(at, &mut w)?;
                    let take = wl.min(MACRO_TEXT - len);
                    buf[len..len + take].copy_from_slice(&w[..take]);
                    len += take;
                }
                Kind::Character => {
                    let c = n.value as u32;
                    if c < 0x80 && len < MACRO_TEXT {
                        buf[len] = c as u8;
                        len += 1;
                    }
                }
                _ => {}
            }
            at = self.next(at)?;
        }
        self.string_literal(&buf[..len])?;
        self.tys.intern(&mut self.system, b"str")
    }

    fn copy_with_const_refs(
        &mut self,
        index: u32,
        cnames: &[[u8; 64]],
        clens: &[usize],
        depth: u32,
    ) -> Result<(), Problem> {
        if index == NO_NODE || depth > 200 {
            return Ok(());
        }
        let n = self.node(index)?;
        if n.kind == Kind::Symbol {
            let mut w = [0u8; NAME];
            let wl = self.word(index, &mut w)?;
            let mut k = 0;
            while k < cnames.len() {
                if wl == clens[k] && w[..wl] == cnames[k][..clens[k]] {
                    self.write(b"(const-param-ref ")?;
                    self.write(&w[..wl])?;
                    return self.write(b")");
                }
                k += 1;
            }
            return self.copy(index);
        }
        if n.kind != Kind::List {
            return self.copy(index);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(index, &mut h)?;
        if &h[..hl] == b"meta" {
            let m = self.child(index, 1)?;
            let inner = self.next(m)?;
            if m != NO_NODE && inner != NO_NODE {
                self.write(b"^")?;
                self.copy_with_const_refs(m, cnames, clens, depth + 1)?;
                self.write(b" ")?;
                return self.copy_with_const_refs(inner, cnames, clens, depth + 1);
            }
        }
        self.write(&[n.bracket.open()])?;
        let mut at = n.first;
        let mut k = 0;
        while at != NO_NODE {
            if k > 0 {
                if n.bracket == cap_common::lisp::node::Bracket::Curly && k % 2 == 0 {
                    self.write(b", ")?;
                } else {
                    self.write(b" ")?;
                }
            }
            self.copy_with_const_refs(at, cnames, clens, depth + 1)?;
            at = self.next(at)?;
            k += 1;
        }
        self.write(&[n.bracket.close()])
    }

    fn find_captures(
        &mut self,
        index: u32,
        pnames: &[[u8; 64]],
        plens: &[usize],
        caps: &mut [Capture; CAPTURES],
        cap_count: &mut usize,
        depth: u32,
    ) -> Result<(), Problem> {
        if index == NO_NODE || depth > 128 {
            return Ok(());
        }
        let n = self.node(index)?;
        if n.kind == Kind::Symbol {
            let mut w = [0u8; NAME];
            let wl = self.word(index, &mut w)?;
            self.record_capture(&w[..wl], false, pnames, plens, caps, cap_count)?;
            return Ok(());
        }
        if n.kind != Kind::List {
            return Ok(());
        }
        let mut h = [0u8; NAME];
        let hl = self.head(index, &mut h)?;
        if (&h[..hl] == b"set!" || &h[..hl] == b"borrow-mut") && n.first != NO_NODE {
            let target = self.child(index, 1)?;
            if target != NO_NODE && self.node(target)?.kind == Kind::Symbol {
                let mut w = [0u8; NAME];
                let wl = self.word(target, &mut w)?;
                self.record_capture(&w[..wl], true, pnames, plens, caps, cap_count)?;
            }
        }
        let mut at = n.first;
        while at != NO_NODE {
            self.find_captures(at, pnames, plens, caps, cap_count, depth + 1)?;
            at = self.next(at)?;
        }
        Ok(())
    }

    pub(super) fn for_iter_expr(&mut self, index: u32) -> Result<Ty, Problem> {
        let pat = self.child(index, 1)?;
        let iter_node = self.next(pat)?;
        let body = self.next(iter_node)?;
        self.write(b"(for-iter ")?;
        self.copy(pat)?;
        self.write(b" ")?;
        let it = self.expression(iter_node, UNKNOWN)?;
        let elem = self.iter_element_type(it)?;
        let mark = self.scope.enter();
        self.bind_simple_pattern(pat, elem)?;
        self.depth += 1;
        self.body(body, UNKNOWN)?;
        self.depth -= 1;
        self.scope.leave(mark);
        self.write(b")")?;
        Ok(self.tys.unit)
    }

    pub(super) fn gen_block_expr(&mut self, index: u32) -> Result<Ty, Problem> {
        let mut at = self.child(index, 1)?;
        self.write(b"(gen-block")?;
        if self.is_map(at)? {
            self.write(b" ")?;
            self.copy(at)?;
            at = self.next(at)?;
        }
        self.depth += 1;
        self.body(at, UNKNOWN)?;
        self.depth -= 1;
        self.write(b")")?;
        self.tys.intern(&mut self.system, b"(generator _ unit)")
    }

    fn impl_attrs(&mut self, map: u32) -> Result<(), Problem> {
        self.write(b"{")?;
        let mut at = self.node(map)?.first;
        let mut first = true;
        while at != NO_NODE {
            let val = self.next(at)?;
            if !first {
                self.write(b", ")?;
            }
            first = false;
            self.copy(at)?;
            if val != NO_NODE {
                self.write(b" ")?;
                if self.is(at, b":trait")? || self.is(at, b":for")? {
                    let ty = self.type_of_type(val)?;
                    if ty != UNKNOWN {
                        self.write_type(ty)?;
                    } else {
                        self.copy(val)?;
                    }
                } else {
                    self.copy(val)?;
                }
                at = self.next(val)?;
            } else {
                at = NO_NODE;
            }
        }
        self.write(b"}")
    }

    pub(super) fn impl_form(&mut self, form: u32) -> Result<(), Problem> {
        let mut at = self.child(form, 1)?;
        self.write(b"(impl ")?;
        if self.is_map(at)? {
            self.impl_attrs(at)?;
            at = self.next(at)?;
        }
        if at != NO_NODE {
            self.write(b" ")?;
            self.copy(at)?;
            at = self.next(at)?;
        }
        let saved = self.depth;
        self.depth = saved + 1;
        while at != NO_NODE {
            self.line()?;
            self.trait_or_impl_item(at)?;
            self.depth = saved + 1;
            at = self.next(at)?;
        }
        self.depth = saved;
        self.write(b")")
    }

    fn include_str_macro(&mut self, path: u32) -> Result<Ty, Problem> {
        let mut name = [0u8; NAME];
        let nl = self.word(path, &mut name)?;
        let mut full = [0u8; 2048];
        let mut w = TextBuf::new(&mut full);
        if nl > 0 && name[0] != b'/' && self.folder_length > 0 {
            put(&mut w, &self.folder[..self.folder_length]);
            put(&mut w, b"/");
        }
        put(&mut w, &name[..nl]);
        let l = w.len();
        let mut buf = [0u8; MACRO_TEXT];
        let mut total = 0usize;
        if let Ok(file) = self.system.open(&full[..l], Access::Read) {
            while total < MACRO_TEXT {
                let got = match self.system.read(file, &mut buf[total..]) {
                    Ok(n) => n,
                    Err(_) => 0,
                };
                if got == 0 {
                    break;
                }
                total += got;
            }
            self.system.close(file);
        }
        self.string_literal(&buf[..total])?;
        self.tys.intern(&mut self.system, b"str")
    }

    fn iter_element_type(&mut self, it: Ty) -> Result<Ty, Problem> {
        if it == UNKNOWN {
            return Ok(UNKNOWN);
        }
        let b = self.base(it)?;
        if self.tys.is(&mut self.system, b, b"range")
            || self.tys.is(&mut self.system, b, b"slice")
            || self.tys.is(&mut self.system, b, b"array")
        {
            return self.tys.element(&mut self.system, b, 1);
        }
        Ok(UNKNOWN)
    }

    pub(super) fn lambda_expr(&mut self, index: u32, want: Ty) -> Result<Ty, Problem> {
        let caps_node = self.child(index, 1)?;
        let params_node = self.next(caps_node)?;
        let ret_node = self.next(params_node)?;
        let body_node = self.next(ret_node)?;
        let is_move = self.is_map(caps_node)? && self.flag_true(caps_node, b":move")?;
        let is_async = self.is_map(caps_node)? && self.flag_true(caps_node, b":async")?;

        let mut want_params = UNKNOWN;
        let mut want_ret = UNKNOWN;
        if want != UNKNOWN {
            let rw = self.resolve(want)?;
            if self.tys.is(&mut self.system, rw, b"closure")
                || self.tys.is(&mut self.system, rw, b"fn")
            {
                let e1 = self.tys.element(&mut self.system, rw, 1)?;
                let e1_text = self.text(e1);
                if e1_text.length > 0 && e1_text.bytes[0] == b'[' {
                    want_params = e1;
                    want_ret = self.tys.element(&mut self.system, rw, 2)?;
                } else {
                    want_params = self.tys.element(&mut self.system, rw, 2)?;
                    want_ret = self.tys.element(&mut self.system, rw, 3)?;
                }
            }
        }

        let mut pnodes = [NO_NODE; 16];
        let mut pnames = [[0u8; 64]; 16];
        let mut plens = [0usize; 16];
        let mut ptypes = [UNKNOWN; 16];
        let mut pcount = 0usize;
        if params_node != NO_NODE {
            let mut at = self.node(params_node)?.first;
            let wp_text = self.text(want_params);
            while at != NO_NODE && pcount < 16 {
                let tnode = self.next(at)?;
                pnodes[pcount] = at;
                let mut inner = at;
                while inner != NO_NODE && self.node(inner)?.kind == Kind::List {
                    let mut ph = [0u8; NAME];
                    let phl = self.head(inner, &mut ph)?;
                    if &ph[..phl] == b"borrow"
                        || &ph[..phl] == b"borrow-mut"
                        || &ph[..phl] == b"mut"
                    {
                        inner = self.child(inner, 1)?;
                    } else {
                        break;
                    }
                }
                let mut nm = [0u8; NAME];
                let nl = if inner != NO_NODE {
                    self.word(inner, &mut nm)?
                } else {
                    0
                };
                let l = nl.min(64);
                pnames[pcount][..l].copy_from_slice(&nm[..l]);
                plens[pcount] = l;
                let mut pt = if tnode != NO_NODE {
                    self.type_of_type(tnode)?
                } else {
                    UNKNOWN
                };
                if pt == UNKNOWN
                    && want_params != UNKNOWN
                    && let Some((a, b)) = element(wp_text.get(), pcount)
                {
                    let mut part = [0u8; TYPE];
                    let pl = (b - a).min(TYPE);
                    part[..pl].copy_from_slice(&wp_text.get()[a..a + pl]);
                    pt = self.tys.intern(&mut self.system, &part[..pl])?;
                }
                ptypes[pcount] = pt;
                pcount += 1;
                at = if tnode == NO_NODE {
                    NO_NODE
                } else {
                    self.next(tnode)?
                };
            }
        }

        let empty_cap = Capture {
            name: [0; 64],
            len: 0,
            mutated: false,
        };
        let mut caps = [empty_cap; CAPTURES];
        let mut cap_count = 0usize;
        self.find_captures(
            body_node,
            &pnames[..pcount],
            &plens[..pcount],
            &mut caps,
            &mut cap_count,
            0,
        )?;

        let mut any_mut = false;
        let mut i = 0;
        while i < cap_count {
            if caps[i].mutated {
                any_mut = true;
            }
            i += 1;
        }

        self.write(b"(lambda [")?;
        let mut c = 0;
        while c < cap_count {
            if c > 0 {
                self.write(b" ")?;
            }
            if is_move {
                self.write(b"{:move ")?;
            } else if caps[c].mutated {
                self.write(b"{:borrow-mut ")?;
            } else {
                self.write(b"{:borrow ")?;
            }
            self.write(&caps[c].name[..caps[c].len])?;
            self.write(b"}")?;
            c += 1;
        }
        self.write(b"] [")?;
        let scope_mark = self.scope.enter();
        let mut k = 0;
        while k < pcount {
            if k > 0 {
                self.write(b", ")?;
            }
            self.copy(pnodes[k])?;
            self.write(b" ")?;
            self.write_type(ptypes[k])?;
            if plens[k] > 0 && &pnames[k][..plens[k]] != b"_" {
                self.scope.bind(
                    &mut self.system,
                    &mut self.tys,
                    &pnames[k][..plens[k]],
                    ptypes[k],
                )?;
            }
            k += 1;
        }
        self.write(b"] ")?;
        let explicit_ret = if ret_node != NO_NODE {
            self.type_of_type(ret_node)?
        } else {
            UNKNOWN
        };
        let target_ret = if explicit_ret != UNKNOWN {
            explicit_ret
        } else {
            want_ret
        };
        let ret_mark = self.out.mark();
        self.write(b" ")?;
        let saved_result = self.result;
        self.result = target_ret;
        let body_ty = if body_node != NO_NODE {
            self.expression(body_node, target_ret)?
        } else {
            self.tys.unit
        };
        self.result = saved_result;
        self.scope.leave(scope_mark);
        self.write(b")")?;

        let mut ret_ty = if explicit_ret != UNKNOWN {
            explicit_ret
        } else if body_ty != UNKNOWN && body_ty != self.integer {
            body_ty
        } else if body_ty == self.integer {
            self.tys.i32_
        } else if want_ret != UNKNOWN {
            want_ret
        } else {
            UNKNOWN
        };
        if is_async {
            ret_ty = self.tys.wrap(&mut self.system, b"future", ret_ty, b"")?;
        }
        let rt_text = self.text(ret_ty);
        if rt_text.length > 0 {
            self.out.insert(ret_mark, rt_text.get())?;
        } else {
            self.out.insert(ret_mark, b"_")?;
        }

        let mut ctype = [0u8; TYPE];
        let mut w = TextBuf::new(&mut ctype);
        put(&mut w, b"(closure [");
        k = 0;
        while k < pcount {
            if k > 0 {
                put(&mut w, b" ");
            }
            let pt = self.text(ptypes[k]);
            put(&mut w, if pt.length == 0 { b"_" } else { pt.get() });
            k += 1;
        }
        put(&mut w, b"] ");
        put(&mut w, if rt_text.length == 0 {
            b"_"
        } else {
            rt_text.get()
        });
        put(&mut w, if any_mut {
            b" {:kind :fn-mut})"
        } else if is_move {
            b" {:kind :fn-once})"
        } else {
            b" {:kind :fn})"
        });
        let cl = w.len();
        self.tys.intern(&mut self.system, &ctype[..cl])
    }

    pub(super) fn let_pat_expr(&mut self, index: u32, want: Ty) -> Result<Ty, Problem> {
        let pat = self.child(index, 1)?;
        let expr = self.next(pat)?;
        let diverge = self.next(expr)?;
        let rest = self.next(diverge)?;
        let scope_mark = self.scope.enter();
        self.write(b"(match ")?;
        let et = self.expression(expr, UNKNOWN)?;
        self.write(b" (")?;
        self.copy(pat)?;
        self.write(b" ")?;
        self.bind_simple_pattern(pat, et)?;
        let bt = if rest != NO_NODE {
            self.depth += 1;
            let t = self.body(rest, want)?;
            self.depth -= 1;
            t
        } else {
            self.write(b"()")?;
            self.tys.unit
        };
        self.scope.leave(scope_mark);
        self.write(b") (_ ")?;
        let never = self.tys.never;
        self.expression(diverge, never)?;
        self.write(b"))")?;
        Ok(bt)
    }

    fn record_capture(
        &mut self,
        word: &[u8],
        mutated: bool,
        pnames: &[[u8; 64]],
        plens: &[usize],
        caps: &mut [Capture; CAPTURES],
        cap_count: &mut usize,
    ) -> Result<(), Problem> {
        if word.is_empty() || word.len() > 64 || word[0] == b':' {
            return Ok(());
        }
        let mut i = 0;
        while i < pnames.len() {
            if word.len() == plens[i] && word == &pnames[i][..plens[i]] {
                return Ok(());
            }
            i += 1;
        }
        if self
            .scope
            .lookup(&mut self.system, &mut self.tys, word)?
            .is_none()
        {
            return Ok(());
        }
        let mut k = 0;
        while k < *cap_count {
            if caps[k].len == word.len() && &caps[k].name[..caps[k].len] == word {
                if mutated {
                    caps[k].mutated = true;
                }
                return Ok(());
            }
            k += 1;
        }
        if *cap_count < CAPTURES {
            caps[*cap_count].name[..word.len()].copy_from_slice(word);
            caps[*cap_count].len = word.len();
            caps[*cap_count].mutated = mutated;
            *cap_count += 1;
        }
        Ok(())
    }

    pub(super) fn template_form(&mut self, form: u32) -> Result<(), Problem> {
        let name = self.child(form, 1)?;
        let map = self.next(name)?;
        let params = self.next(map)?;
        let body = self.next(params)?;
        if params == NO_NODE || body == NO_NODE {
            return self.copy(form);
        }
        let mut cnames = [[0u8; 64]; 8];
        let mut clens = [0usize; 8];
        let mut ccount = 0usize;
        let mut at = self.node(params)?.first;
        while at != NO_NODE && ccount < 8 {
            let mut ph = [0u8; NAME];
            let phl = self.head(at, &mut ph)?;
            if &ph[..phl] == b"const-param" {
                let pn = self.child(at, 1)?;
                let mut w = [0u8; NAME];
                let wl = self.word(pn, &mut w)?;
                let l = wl.min(64);
                cnames[ccount][..l].copy_from_slice(&w[..l]);
                clens[ccount] = l;
                ccount += 1;
            }
            at = self.next(at)?;
        }
        if ccount == 0 {
            return self.copy(form);
        }
        self.write(b"(template ")?;
        self.copy(name)?;
        self.write(b" ")?;
        self.copy(map)?;
        self.write(b" ")?;
        self.copy(params)?;
        self.write(b" ")?;
        self.copy_with_const_refs(body, &cnames[..ccount], &clens[..ccount], 0)?;
        self.write(b")")
    }

    pub(super) fn trait_call_expr(&mut self, index: u32) -> Result<Ty, Problem> {
        let tr = self.child(index, 1)?;
        let method = self.next(tr)?;
        let mut at = self.next(method)?;
        self.write(b"(trait-call ")?;
        let ty = self.type_of_type(tr)?;
        if ty != UNKNOWN {
            self.write_type(ty)?;
        } else {
            self.copy(tr)?;
        }
        self.write(b" ")?;
        self.copy(method)?;
        while at != NO_NODE {
            self.write(b" ")?;
            self.expression(at, UNKNOWN)?;
            at = self.next(at)?;
        }
        self.write(b")")?;
        Ok(UNKNOWN)
    }

    pub(super) fn trait_form(&mut self, form: u32) -> Result<(), Problem> {
        let name = self.child(form, 1)?;
        let mut at = self.next(name)?;
        self.write(b"(trait ")?;
        self.copy(name)?;
        if self.is_map(at)? {
            self.write(b" ")?;
            self.copy(at)?;
            at = self.next(at)?;
        }
        if at != NO_NODE {
            self.write(b" ")?;
            self.copy(at)?;
            at = self.next(at)?;
        }
        let saved = self.depth;
        self.depth = saved + 1;
        while at != NO_NODE {
            self.line()?;
            self.trait_or_impl_item(at)?;
            self.depth = saved + 1;
            at = self.next(at)?;
        }
        self.depth = saved;
        self.write(b")")
    }

    fn trait_or_impl_item(&mut self, item: u32) -> Result<(), Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(item, &mut h)?;
        match &h[..hl] {
            b"declare" | b"defn" => self.function(item, &h[..hl] == b"defn"),
            b"deftype" => {
                let name = self.child(item, 1)?;
                let t = self.next(name)?;
                self.write(b"(deftype ")?;
                self.copy(name)?;
                self.write(b" ")?;
                let ty = self.type_of_type(t)?;
                if ty != UNKNOWN {
                    self.write_type(ty)?;
                } else {
                    self.copy(t)?;
                }
                self.write(b")")
            }
            b"defconst" => {
                let name = self.child(item, 1)?;
                let t = self.next(name)?;
                let e = self.next(t)?;
                self.write(b"(def ^:const ")?;
                self.copy(name)?;
                self.write(b" ")?;
                let ty = self.type_of_type(t)?;
                self.write_type(ty)?;
                self.write(b" ")?;
                self.expression(e, ty)?;
                self.write(b")")
            }
            _ => self.copy(item),
        }
    }

    pub(super) fn yield_expr(&mut self, index: u32) -> Result<Ty, Problem> {
        let e = self.child(index, 1)?;
        self.write(b"(yield")?;
        if e != NO_NODE {
            self.write(b" ")?;
            self.expression(e, UNKNOWN)?;
        }
        self.write(b")")?;
        Ok(self.tys.unit)
    }
}
