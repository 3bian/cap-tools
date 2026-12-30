// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::text::text_buf::TextBuf;

use crate::problem::Problem;
use crate::scope::item::Item;
use crate::tys::{TYPE, Ty, UNKNOWN, count, element, put};

use super::{NAME, Text, Typing, builtin, last_dot, suffix};

const VOLATILE: [&[u8]; 2] = [b"read_volatile", b"write_volatile"];

impl Typing {
    pub(super) fn adjust(&mut self, mark: u64, have: Ty, want: Ty) -> Result<(), Problem> {
        let have_lease = self.tys.is(&mut self.system, have, b"lease");
        let want_lease = self.tys.is(&mut self.system, want, b"lease");
        if want_lease && !have_lease {
            let mut mode = [0u8; 64];
            let x = self.text(want);
            let kind = match element(x.get(), 1) {
                Some((a, b)) => {
                    mode[..b - a].copy_from_slice(&x.get()[a..b]);
                    &mode[..b - a]
                }
                None => b"read",
            };
            self.out.insert(
                mark,
                if kind == b"write" {
                    b"(borrow-mut "
                } else {
                    b"(borrow "
                },
            )?;
            self.write(b")")?;
        } else if !want_lease && have_lease && want != UNKNOWN {
            self.out.insert(mark, b"(deref ")?;
            self.write(b")")?;
        }
        Ok(())
    }

    pub(super) fn after_self(&mut self, params: Ty) -> Result<Ty, Problem> {
        let params = self.text(params);
        let mut rest = [0u8; TYPE];
        let mut rw = TextBuf::new(&mut rest);
        put(&mut rw, b"[");
        let n = count(params.get());
        let mut k = 2;
        while k < n {
            if k > 2 {
                put(&mut rw, b" ");
            }
            if let Some((a, bb)) = element(params.get(), k) {
                put(&mut rw, &params.get()[a..bb]);
            }
            k += 1;
        }
        put(&mut rw, b"]");
        let rl = rw.len();
        self.tys.intern(&mut self.system, &rest[..rl])
    }

    pub(super) fn arguments(&mut self, first: u32, params: Ty, named: bool) -> Result<(), Problem> {
        let x = self.text(params);
        let mut at = first;
        let mut k = 0;
        while at != NO_NODE {
            self.write(b" ")?;
            let slot = if named { 2 * k + 1 } else { k };
            let want = match element(x.get(), slot) {
                Some((a, b)) => {
                    let mut part = [0u8; TYPE];
                    part[..b - a].copy_from_slice(&x.get()[a..b]);
                    self.tys.intern(&mut self.system, &part[..b - a])?
                }
                None => UNKNOWN,
            };
            let arg_mark = self.out.mark();
            let got = self.expression(at, want)?;
            if want != UNKNOWN
                && self.tys.is(&mut self.system, want, b"option")
                && self.tys.is(&mut self.system, got, b"lease")
            {
                let want_inner = self.tys.element(&mut self.system, want, 1)?;
                let got_inner = self.tys.element(&mut self.system, got, 2)?;
                if self.tys.is(&mut self.system, want_inner, b"lease")
                    && self.tys.is(&mut self.system, got_inner, b"option")
                {
                    let mut v = [0u8; NAME];
                    let vl = self.fresh(b"r", &mut v);
                    let mut head = [0u8; NAME + 16];
                    let mut hw = TextBuf::new(&mut head);
                    put(&mut hw, b"(if-some [");
                    put(&mut hw, &v[..vl]);
                    put(&mut hw, b" ");
                    let hl = hw.len();
                    self.out.insert(arg_mark, &head[..hl])?;
                    self.write(b"] (make ")?;
                    self.write_type(want)?;
                    self.write(b" ")?;
                    self.write(&v[..vl])?;
                    self.write(b") (make ")?;
                    self.write_type(want)?;
                    self.write(b"))")?;
                }
            }
            at = self.next(at)?;
            k += 1;
        }
        Ok(())
    }

    pub(super) fn call(&mut self, index: u32, want: Ty) -> Result<Ty, Problem> {
        let f = self.child(index, 0)?;
        let first = self.next(f)?;
        let mut name = [0u8; NAME];
        let mut nl = self.word(f, &mut name)?;
        let mut fh = [0u8; NAME];
        let fl = if self.node(f)?.kind == Kind::List {
            self.head(f, &mut fh)?
        } else {
            0
        };
        if &fh[..fl] == b"instance" && first == NO_NODE {
            let g = self.child(f, 1)?;
            let mut gname = [0u8; NAME];
            let gl = self.word(g, &mut gname)?;
            let t = self.next(g)?;
            if t != NO_NODE
                && !self.marked(b"d/", &gname[..gl])?
                && let Some(k) = library_function(&gname[..gl], b"mem", &[b"size_of", b"align_of"])
            {
                self.write(if k == 0 { b"(sizeof " } else { b"(alignof " })?;
                let ty = self.type_of_type(t)?;
                let x = self.text(ty);
                self.write(x.get())?;
                self.write(b")")?;
                return Ok(self.tys.usize_);
            }
        }
        if &fh[..fl] == b"instance" {
            let g = self.child(f, 1)?;
            let mut gname = [0u8; NAME];
            let gl = self.word(g, &mut gname)?;
            if let Some(t) = self.generic_call(&gname[..gl], first, f)? {
                return Ok(t);
            }
            let mut own = [0u8; NAME];
            let ol = self.own_path(&gname[..gl], &mut own)?;
            if ol > 0
                && let Some(t) = self.generic_call(&own[..ol], first, f)?
            {
                return Ok(t);
            }
            self.outside(&[
                b"a turbofish call of `",
                &gname[..gl],
                b"`, which is not a generic function of this file",
            ]);
        }
        if first != NO_NODE
            && self.next(first)? == NO_NODE
            && library_function(&name[..nl], b"mem", &[b"forget"]).is_some()
            && !self.marked(b"d/", &name[..nl])?
        {
            self.write(b"(forget ")?;
            self.expression(first, UNKNOWN)?;
            self.write(b")")?;
            return Ok(self.tys.unit);
        }
        if first != NO_NODE
            && self.next(first)? == NO_NODE
            && library_function(&name[..nl], b"mem", &[b"drop"]).is_some()
            && !self.marked(b"d/", &name[..nl])?
        {
            self.write(b"(drop ")?;
            self.expression(first, UNKNOWN)?;
            self.write(b")")?;
            return Ok(self.tys.unit);
        }
        if first != NO_NODE
            && self.next(first)? == NO_NODE
            && library_function(&name[..nl], b"ptr", &[b"drop_in_place"]).is_some()
            && !self.marked(b"d/", &name[..nl])?
        {
            self.write(b"(drop-in-place ")?;
            self.expression(first, UNKNOWN)?;
            self.write(b")")?;
            return Ok(self.tys.unit);
        }
        if first != NO_NODE
            && self.next(first)? == NO_NODE
            && !self.marked(b"d/", &name[..nl])?
            && let Some(k) = library_function(
                &name[..nl],
                b"panic",
                &[b"catch_unwind", b"resume_unwind", b"panic_any"],
            )
        {
            if k == 0 {
                self.write(b"(catch-unwind ")?;
                let ft = self.expression(first, UNKNOWN)?;
                self.write(b")")?;
                if want != UNKNOWN && self.tys.is(&mut self.system, want, b"result") {
                    return Ok(want);
                }
                let ok_ty = if ft != UNKNOWN
                    && (self.tys.is(&mut self.system, ft, b"closure")
                        || self.tys.is(&mut self.system, ft, b"fn"))
                {
                    self.tys.element(&mut self.system, ft, 2)?
                } else {
                    UNKNOWN
                };
                let ok_x = self.text(ok_ty);
                let mut rt = [0u8; TYPE];
                let mut rw = TextBuf::new(&mut rt);
                put(&mut rw, b"(result ");
                put(&mut rw, if ok_x.length == 0 { b"_" } else { ok_x.get() });
                put(&mut rw, b" (opaque))");
                let rl = rw.len();
                return self.tys.intern(&mut self.system, &rt[..rl]);
            } else if k == 1 {
                self.write(b"(unwind-resume ")?;
                self.expression(first, UNKNOWN)?;
                self.write(b")")?;
                return Ok(self.tys.never);
            } else {
                self.write(b"(panic {:mode :unwind} ")?;
                self.expression(first, UNKNOWN)?;
                self.write(b")")?;
                return Ok(self.tys.never);
            }
        }
        if first != NO_NODE
            && self.next(first)? == NO_NODE
            && (name[..nl] == *b"Pin.new"
                || name[..nl] == *b"Pin.new_unchecked"
                || name[..nl].ends_with(b".Pin.new")
                || name[..nl].ends_with(b".Pin.new_unchecked"))
        {
            self.write(b"(pin-new ")?;
            let inner = self.expression(first, UNKNOWN)?;
            self.write(b")")?;
            return self.tys.wrap(&mut self.system, b"pinned", inner, b"");
        }
        if name[..nl] == *b"MaybeUninit.uninit" || name[..nl].ends_with(b".MaybeUninit.uninit") {
            let ut = if want != UNKNOWN && self.tys.is(&mut self.system, want, b"uninit") {
                want
            } else {
                self.tys.intern(&mut self.system, b"(uninit _)")?
            };
            self.write(b"(undef ")?;
            self.write_type(ut)?;
            self.write(b")")?;
            return Ok(ut);
        }
        if name[..nl] == *b"MaybeUninit.zeroed" || name[..nl].ends_with(b".MaybeUninit.zeroed") {
            let ut = if want != UNKNOWN && self.tys.is(&mut self.system, want, b"uninit") {
                want
            } else {
                self.tys.intern(&mut self.system, b"(uninit _)")?
            };
            self.write(b"(zero-init ")?;
            self.write_type(ut)?;
            self.write(b")")?;
            return Ok(ut);
        }
        if first != NO_NODE
            && (name[..nl] == *b"MaybeUninit.new" || name[..nl].ends_with(b".MaybeUninit.new"))
        {
            let inner_want = if want != UNKNOWN && self.tys.is(&mut self.system, want, b"uninit") {
                self.tys.element(&mut self.system, want, 1)?
            } else {
                UNKNOWN
            };
            let mark = self.out.mark();
            let it = self.expression(first, inner_want)?;
            let it = if it == self.integer {
                if inner_want != UNKNOWN {
                    inner_want
                } else {
                    self.tys.i32_
                }
            } else {
                it
            };
            let ut = self.tys.wrap(&mut self.system, b"uninit", it, b"")?;
            let ux = self.text(ut);
            let mut head = [0u8; TYPE + 8];
            let mut hw = TextBuf::new(&mut head);
            put(&mut hw, b"(the ");
            put(
                &mut hw,
                if ux.length == 0 {
                    b"(uninit _)"
                } else {
                    ux.get()
                },
            );
            put(&mut hw, b" ");
            let hl = hw.len();
            self.out.insert(mark, &head[..hl])?;
            self.write(b")")?;
            return Ok(ut);
        }
        if first != NO_NODE && self.next(first)? == NO_NODE && !self.marked(b"d/", &name[..nl])? {
            let ctor: (&[u8], &[u8]) =
                if name[..nl] == *b"Box.new" || name[..nl].ends_with(b".Box.new") {
                    (b"rust/Box.new", b"own")
                } else if name[..nl] == *b"Rc.new" || name[..nl].ends_with(b".Rc.new") {
                    (b"rust/Rc.new", b"shared")
                } else if name[..nl] == *b"Arc.new" || name[..nl].ends_with(b".Arc.new") {
                    (b"rust/Arc.new", b"shared")
                } else if name[..nl] == *b"Cell.new"
                    || name[..nl].ends_with(b".Cell.new")
                    || name[..nl] == *b"UnsafeCell.new"
                    || name[..nl].ends_with(b".UnsafeCell.new")
                    || name[..nl] == *b"RefCell.new"
                    || name[..nl].ends_with(b".RefCell.new")
                {
                    (b"rust/Cell.new", b"cell")
                } else {
                    (b"", b"")
                };
            if !ctor.0.is_empty() {
                let inner_want = if want != UNKNOWN && self.tys.is(&mut self.system, want, ctor.1) {
                    self.tys.element(&mut self.system, want, 1)?
                } else {
                    UNKNOWN
                };
                self.write(b"(")?;
                self.write(ctor.0)?;
                self.write(b" ")?;
                let it = self.expression(first, inner_want)?;
                self.write(b")")?;
                let it = if it == self.integer {
                    if inner_want != UNKNOWN {
                        inner_want
                    } else {
                        self.tys.i32_
                    }
                } else {
                    it
                };
                return self.tys.wrap(&mut self.system, ctor.1, it, b"");
            }
        }
        if first != NO_NODE && self.next(first)? == NO_NODE {
            let float: &[u8] = match &name[..nl] {
                b"f32.from_bits" => b"f32",
                b"f64.from_bits" => b"f64",
                _ => b"",
            };
            if !float.is_empty() {
                let bits: &[u8] = if float == b"f32" { b"u32" } else { b"u64" };
                let want = self.tys.intern(&mut self.system, bits)?;
                self.write(b"(cast.bits ")?;
                self.write(float)?;
                self.write(b" ")?;
                self.expression(first, want)?;
                self.write(b")")?;
                return self.tys.intern(&mut self.system, float);
            }
        }
        if first != NO_NODE
            && let Some(dot) = super::first_dot(&name[..nl])
            && super::integer_type(&name[..dot])
            && !super::std_methods::integer_form(&name[dot + 1..nl], false).is_empty()
        {
            let t = self.tys.intern(&mut self.system, &name[..dot])?;
            let mut m = [0u8; NAME];
            let ml = nl - dot - 1;
            m[..ml].copy_from_slice(&name[dot + 1..nl]);
            let mark = self.out.mark();
            self.expression(first, t)?;
            let rest = self.next(first)?;
            return self.std_method(mark, t, &m[..ml], rest, want, true);
        }
        if let Some(t) = self.atomic_new(&name[..nl], first, want)? {
            return Ok(t);
        }
        if let Some(t) = self.atomic_fence_call(&name[..nl], first)? {
            return Ok(t);
        }
        if let Some(k) = library_function(&name[..nl], b"ptr", &VOLATILE)
            && first != NO_NODE
            && !self.marked(b"d/", &name[..nl])?
        {
            let write = k == 1;
            let mark = self.out.mark();
            let pt = self.expression(first, UNKNOWN)?;
            let value = if write { self.next(first)? } else { NO_NODE };
            return self.volatile_access(mark, pt, write, value);
        }
        if self
            .scope
            .lookup(&mut self.system, &mut self.tys, &name[..nl])?
            .is_none()
        {
            let mut r = [0u8; NAME];
            let rl = self.imported_name(&name[..nl], &mut r)?;
            if rl > 0 {
                name = r;
                nl = rl;
            }
        }
        let mut q = [0u8; NAME];
        let mut own = [0u8; NAME];
        let ol = if self
            .scope
            .lookup(&mut self.system, &mut self.tys, &name[..nl])?
            .is_none()
        {
            self.own_path(&name[..nl], &mut own)?
        } else {
            0
        };
        let ql = if ol > 0 {
            0
        } else {
            self.through_module(&name[..nl], &mut q)?
        };
        if ol > 0 {
            name = own;
            nl = ol;
        } else if ql > 0 {
            if self.through_foreign {
                self.import_qualified(&q[..ql])?;
            }
            name = q;
            nl = ql;
        } else if nl > 0
            && name[0].is_ascii_lowercase()
            && last_dot(&name[..nl]).is_some()
            && !name[..nl].starts_with(b"rust/")
            && !self.marked(b"d/", &name[..nl])?
        {
            let mut f = [0u8; NAME];
            f[..nl].copy_from_slice(&name[..nl]);
            self.import_qualified(&f[..nl])?;
        }
        let fname = &name[..nl];
        if fname == b"Some" {
            let inner = if want != UNKNOWN && self.tys.is(&mut self.system, want, b"option") {
                self.tys.element(&mut self.system, want, 1)?
            } else {
                UNKNOWN
            };
            let mark = self.out.mark();
            self.write(b" ")?;
            let t = self.expression(first, inner)?;
            self.write(b")")?;
            let t = if inner != UNKNOWN { inner } else { t };
            let t = if t == self.integer { self.tys.i32_ } else { t };
            let ot = self.tys.wrap(&mut self.system, b"option", t, b"")?;
            let x = self.text(ot);
            let mut head = [0u8; TYPE + 8];
            head[..6].copy_from_slice(b"(make ");
            let hl = if x.length == 0 {
                head[6..14].copy_from_slice(b"(option ");
                head[14..16].copy_from_slice(b"_)");
                16
            } else {
                head[6..6 + x.length].copy_from_slice(x.get());
                6 + x.length
            };
            self.out.insert(mark, &head[..hl])?;
            return Ok(ot);
        }
        if fname == b"Ok" || fname == b"Err" {
            return self.result_case(fname, first, want);
        }
        if let Some(ty) = self.scope.lookup(&mut self.system, &mut self.tys, fname)? {
            let rty = self.resolve(ty)?;
            self.write(b"(")?;
            self.write(fname)?;
            let e1 = self.tys.element(&mut self.system, rty, 1)?;
            let e1_text = self.text(e1);
            let (params, ret_slot) = if e1_text.length > 0 && e1_text.bytes[0] == b'[' {
                (e1, 2)
            } else {
                (self.tys.element(&mut self.system, rty, 2)?, 3)
            };
            self.arguments(first, params, false)?;
            self.write(b")")?;
            return self.tys.element(&mut self.system, rty, ret_slot);
        }
        if let Some(t) = self.generic_call(fname, first, NO_NODE)? {
            return Ok(t);
        }
        let mut e = self.scope.item(&mut self.system, fname)?;
        if e.item != Item::Function && last_dot(fname).is_some() {
            let mut cur = [0u8; NAME];
            let mut cl = fname.len().min(NAME);
            cur[..cl].copy_from_slice(&fname[..cl]);
            let mut hops = 0;
            while hops < 4 && e.item != Item::Function {
                let mut moved = false;
                if 3 + cl <= NAME {
                    let mut rk = [0u8; NAME];
                    rk[..3].copy_from_slice(b"rx/");
                    rk[3..3 + cl].copy_from_slice(&cur[..cl]);
                    let re = self.scope.item(&mut self.system, &rk[..3 + cl])?;
                    if re.item == Item::Value && re.ty != UNKNOWN {
                        let tx = self.text(re.ty);
                        if tx.length > 0 && tx.length <= NAME {
                            cur[..tx.length].copy_from_slice(tx.get());
                            cl = tx.length;
                            moved = true;
                        }
                    }
                }
                if !moved
                    && let Some(dot) = last_dot(&cur[..cl])
                    && 3 + dot <= NAME
                {
                    let mut rk = [0u8; NAME];
                    rk[..3].copy_from_slice(b"rx/");
                    rk[3..3 + dot].copy_from_slice(&cur[..dot]);
                    let re = self.scope.item(&mut self.system, &rk[..3 + dot])?;
                    if re.item == Item::Value && re.ty != UNKNOWN {
                        let tx = self.text(re.ty);
                        let tail_len = cl - dot;
                        if tx.length > 0 && tx.length + tail_len <= NAME {
                            let mut next = [0u8; NAME];
                            next[..tx.length].copy_from_slice(tx.get());
                            next[tx.length..tx.length + tail_len].copy_from_slice(&cur[dot..cl]);
                            cur = next;
                            cl = tx.length + tail_len;
                            moved = true;
                        }
                    }
                }
                if !moved {
                    break;
                }
                e = self.scope.item(&mut self.system, &cur[..cl])?;
                hops += 1;
            }
        }
        if e.item != Item::Function && nl + 5 <= NAME && last_dot(fname).is_some() {
            let mut f = [0u8; NAME];
            f[..5].copy_from_slice(b"rust/");
            f[5..5 + nl].copy_from_slice(fname);
            let c = self.scope.item(&mut self.system, &f[..5 + nl])?;
            if c.item == Item::Function {
                self.write(b"(")?;
                self.write(&f[..5 + nl])?;
                self.library_use(&f[..5 + nl])?;
                self.arguments(first, c.ty, true)?;
                self.write(b")")?;
                return Ok(c.extra);
            }
            if let Some((_, ret)) = super::library_signature(fname) {
                self.write(b"(")?;
                self.write(&f[..5 + nl])?;
                self.library_use(&f[..5 + nl])?;
                let mut at = first;
                while at != NO_NODE {
                    self.write(b" ")?;
                    self.expression(at, UNKNOWN)?;
                    at = self.next(at)?;
                }
                self.write(b")")?;
                return self.tys.intern(&mut self.system, ret);
            }
        }
        match e.item {
            Item::Function => {
                if let Some(t) = self.constructed(fname, first, e.ty, e.extra)? {
                    return Ok(t);
                }
                let mut q = [0u8; NAME];
                let ql = self.moved_impl_name(fname, &mut q)?;
                self.write(b"(")?;
                if ql > 0 {
                    self.write(&q[..ql])?;
                } else {
                    self.write(fname)?;
                }
                self.arguments(first, e.ty, true)?;
                self.write(b")")?;
                return Ok(e.extra);
            }
            Item::Record => {
                self.write(b"(make ")?;
                self.write(fname)?;
                self.write(b" ")?;
                self.positional(first, e.ty)?;
                self.write(b")")?;
                return self.tys.intern(&mut self.system, fname);
            }
            _ => {}
        }
        if let Some(dot) = last_dot(fname) {
            let mut o = self.scope.item(&mut self.system, &fname[..dot])?;
            if o.item == Item::None {
                let mut target = [0u8; NAME];
                let tl = self.follow_reexport(&fname[..dot], &mut target)?;
                if tl > 0 {
                    o = self.scope.item(&mut self.system, &target[..tl])?;
                }
            }
            if o.item == Item::Variant {
                let fields = self.case_fields(o.ty, &fname[dot + 1..])?;
                self.write(b"(make ")?;
                self.write(&fname[..dot])?;
                self.write(b" [:")?;
                self.write(&fname[dot + 1..])?;
                if first != NO_NODE {
                    self.write(b" ")?;
                    self.positional(first, fields)?;
                }
                self.write(b"])")?;
                return self.tys.intern(&mut self.system, &fname[..dot]);
            }
        }
        self.write(b"(")?;
        if nl > 0 {
            self.write(fname)?;
        } else {
            self.expression(f, UNKNOWN)?;
        }
        let mut at = first;
        while at != NO_NODE {
            self.write(b" ")?;
            self.expression(at, UNKNOWN)?;
            at = self.next(at)?;
        }
        self.write(b")")?;
        Ok(UNKNOWN)
    }

    pub(crate) fn lookup_method(
        &mut self,
        h: &Text,
        m: &[u8],
    ) -> Result<(crate::scope::entry::Entry, bool), Problem> {
        let mut full = [0u8; NAME + 8];
        let mut w = TextBuf::new(&mut full);
        put(&mut w, h.get());
        put(&mut w, b".");
        put(&mut w, m);
        let fl = w.len();
        let e = self.scope.item(&mut self.system, &full[..fl])?;
        if e.item == Item::Function {
            return Ok((e, false));
        }
        let mut f = [0u8; NAME + 16];
        f[..5].copy_from_slice(b"rust/");
        f[5..5 + fl].copy_from_slice(&full[..fl]);
        let c = self.scope.item(&mut self.system, &f[..5 + fl])?;
        Ok((c, true))
    }

    pub(super) fn method(&mut self, index: u32, m: &[u8], want: Ty) -> Result<Ty, Problem> {
        let receiver = self.child(index, 1)?;
        let first = self.next(receiver)?;
        let mark = self.out.mark();
        let mut receiver_want = UNKNOWN;
        if first != NO_NODE && self.node(receiver)?.kind == Kind::Integer {
            let mut t = [0u8; NAME];
            let l = self.word(receiver, &mut t)?;
            if suffix(&t[..l]).is_empty() {
                let at = self.out.mark();
                let a = self.expression(first, UNKNOWN)?;
                self.out.truncate(at);
                let a = self.resolve(a)?;
                if a != UNKNOWN && a != self.integer && self.is_integer(a) {
                    receiver_want = a;
                } else if want != UNKNOWN && self.is_integer(want) {
                    receiver_want = want;
                }
            }
        }
        if receiver_want == UNKNOWN && super::std_methods::mutating_slice_method(m) {
            receiver_want = self.tys.intern(&mut self.system, b"(slice-mut _)")?;
        }
        let rt = self.expression(receiver, receiver_want)?;
        if let Some(t) = self.atomic_method(mark, rt, m, first)? {
            return Ok(t);
        }
        let write = m == b"write_volatile";
        if (m == b"read_volatile" && first == NO_NODE)
            || (write && first != NO_NODE && self.next(first)? == NO_NODE)
        {
            let r = self.resolve(rt)?;
            if self.tys.is(&mut self.system, r, b"ptr") {
                return self.volatile_access(mark, rt, write, first);
            }
        }
        let rb = if rt == UNKNOWN {
            UNKNOWN
        } else {
            self.base(rt)?
        };
        if m == b"to_bits" && first == NO_NODE && rt != UNKNOWN {
            let float = self.tys.is(&mut self.system, rb, b"f32");
            if float || self.tys.is(&mut self.system, rb, b"f64") {
                let bits: &[u8] = if float {
                    b"(cast.bits u32 "
                } else {
                    b"(cast.bits u64 "
                };
                self.out.insert(mark, bits)?;
                if self.tys.is(&mut self.system, rt, b"lease") {
                    self.out.insert(mark + bits.len() as u64, b"(deref ")?;
                    self.write(b")")?;
                }
                self.write(b")")?;
                return self.tys.intern(&mut self.system, &bits[11..14]);
            }
        }
        if m == b"as_bytes"
            && first == NO_NODE
            && (rt == UNKNOWN || self.tys.is(&mut self.system, rb, b"str"))
        {
            self.out.insert(mark, b"(bytes ")?;
            self.write(b")")?;
            return self.tys.intern(&mut self.system, b"(slice u8)");
        }
        let r = self.resolve(rt)?;
        let named = self.tys.through(&mut self.system, r)?;
        let b = self.base(rt)?;
        let mut h = self.head_of(named);
        let own = self.lookup_method(&h, m)?;
        if own.0.item != Item::Function && named != b {
            h = self.head_of(b);
        }
        let ol = self.own_prefix(h.get());
        if ol > 0 {
            let mut t = Text::new();
            let l = h.length - ol;
            t.bytes[..l].copy_from_slice(&h.get()[ol..]);
            t.length = l;
            h = t;
        }
        let mut full = [0u8; NAME];
        let mut w = TextBuf::new(&mut full);
        put(&mut w, h.get());
        put(&mut w, b".");
        put(&mut w, m);
        let fl = w.len();
        if h.get().contains(&b'.') {
            let mut f = [0u8; NAME];
            f[..fl].copy_from_slice(&full[..fl]);
            self.import_qualified(&f[..fl])?;
        }
        if crate::instance::is_instance(h.get()) {
            let key = self.key(b"gi/", h.get());
            let gi = self.scope.item(&mut self.system, &key.0[..key.1])?;
            if gi.item == Item::Value {
                let template = self.text(gi.ty);
                let mut member = [0u8; NAME + 8];
                let mut mw = TextBuf::new(&mut member);
                put(&mut mw, template.get());
                put(&mut mw, b".");
                put(&mut mw, m);
                let ml = mw.len();
                if let Some(t) = self.member_call(&member[..ml], mark, rt, first)? {
                    return Ok(t);
                }
                self.outside(&[
                    b"a method `",
                    m,
                    b"` of an instance of generic struct `",
                    template.get(),
                    b"` that its `impl` does not make",
                ]);
                return Ok(UNKNOWN);
            }
        }
        let mut fl = fl;
        let mut moved_origin = false;
        let mut e = self.scope.item(&mut self.system, &full[..fl])?;
        if e.item != Item::Function
            && !h.get().contains(&b'.')
            && h.length > 0
            && h.bytes[0] != b'('
        {
            let mut q = [0u8; NAME];
            let ql = self.qualify_method_type(h.get(), &mut q)?;
            if ql > 0 && ql + 1 + m.len() <= NAME {
                let mut qf = [0u8; NAME];
                qf[..ql].copy_from_slice(&q[..ql]);
                qf[ql] = b'.';
                qf[ql + 1..ql + 1 + m.len()].copy_from_slice(m);
                let qe = self.scope.item(&mut self.system, &qf[..ql + 1 + m.len()])?;
                if qe.item == Item::Function {
                    e = qe;
                }
            }
        }
        if e.item != Item::Function
            && let Some(dot) = last_dot(h.get())
        {
            let short_type = &h.get()[dot + 1..];
            if short_type.len() + 1 + m.len() <= NAME {
                let mut sm = [0u8; NAME];
                sm[..short_type.len()].copy_from_slice(short_type);
                sm[short_type.len()] = b'.';
                sm[short_type.len() + 1..short_type.len() + 1 + m.len()].copy_from_slice(m);
                let sml = short_type.len() + 1 + m.len();
                let se = self.scope.item(&mut self.system, &sm[..sml])?;
                if se.item == Item::Function {
                    e = se;
                    if sml + 2 <= NAME {
                        let mut ok = [0u8; NAME];
                        ok[..2].copy_from_slice(b"o/");
                        ok[2..2 + sml].copy_from_slice(&sm[..sml]);
                        let oe = self.scope.item(&mut self.system, &ok[..2 + sml])?;
                        if oe.item == Item::Value && oe.ty != UNKNOWN {
                            let mo = self.text(oe.ty);
                            if mo.length > 0
                                && mo.get() != &h.get()[..dot]
                                && mo.length + 1 + sml <= NAME
                            {
                                full[..mo.length].copy_from_slice(mo.get());
                                full[mo.length] = b'.';
                                full[mo.length + 1..mo.length + 1 + sml]
                                    .copy_from_slice(&sm[..sml]);
                                fl = mo.length + 1 + sml;
                                moved_origin = true;
                                let mut f = [0u8; NAME];
                                f[..fl].copy_from_slice(&full[..fl]);
                                self.import_qualified_item(mo.get(), &sm[..sml], &f[..fl])?;
                            }
                        }
                    }
                }
            }
        }
        let mut name = [0u8; NAME + 8];
        let mut name_length = 0;
        if e.item == Item::Function {
            let mut mname = [0u8; NAME];
            let ml = if moved_origin {
                0
            } else {
                self.moved_impl_name(&full[..fl], &mut mname)?
            };
            if ml > 0 {
                name[..ml].copy_from_slice(&mname[..ml]);
                name_length = ml;
            } else {
                let mut q = [0u8; NAME];
                let ql = if moved_origin {
                    0
                } else {
                    self.qualify_method_type(h.get(), &mut q)?
                };
                if ql > 0 && ql + 1 + m.len() <= name.len() {
                    name[..ql].copy_from_slice(&q[..ql]);
                    name[ql] = b'.';
                    name[ql + 1..ql + 1 + m.len()].copy_from_slice(m);
                    name_length = ql + 1 + m.len();
                } else {
                    name[..fl].copy_from_slice(&full[..fl]);
                    name_length = fl;
                }
            }
        } else if !(h.get() == b"slice" || h.get() == b"slice-mut") || {
            let elem = self.tys.element(&mut self.system, b, 1)?;
            elem == UNKNOWN || self.text(elem).get() == b"u8"
        } {
            let mut f = [0u8; NAME + 8];
            f[..5].copy_from_slice(b"rust/");
            f[5..5 + fl].copy_from_slice(&full[..fl]);
            let mut c = self.scope.item(&mut self.system, &f[..5 + fl])?;
            let mut fl = fl;
            if c.item != Item::Function {
                let a = self.tys.through(&mut self.system, rt)?;
                let ah = self.head_of(a);
                let from = if ah.length > 0 && ah.bytes[0] != b'(' {
                    match last_dot(ah.get()) {
                        Some(d) => d + 1,
                        None => 0,
                    }
                } else {
                    0
                };
                let al = ah.length - from;
                if al > 0 && ah.bytes[0] != b'(' && 5 + al + 1 + m.len() <= f.len() {
                    f[5..5 + al].copy_from_slice(&ah.get()[from..]);
                    f[5 + al] = b'.';
                    f[6 + al..6 + al + m.len()].copy_from_slice(m);
                    fl = al + 1 + m.len();
                    c = self.scope.item(&mut self.system, &f[..5 + fl])?;
                }
            }
            if c.item == Item::Function {
                e = c;
                name[..5 + fl].copy_from_slice(&f[..5 + fl]);
                name_length = 5 + fl;
                self.library_use(&f[..5 + fl])?;
                if f[..5 + fl].starts_with(b"rust/System.") {
                    self.import_system()?;
                }
            }
        }
        if e.item == Item::Function {
            let params = self.text(e.ty);
            let self_type = match element(params.get(), 1) {
                Some((a, bb)) => {
                    let mut part = [0u8; TYPE];
                    part[..bb - a].copy_from_slice(&params.get()[a..bb]);
                    self.tys.intern(&mut self.system, &part[..bb - a])?
                }
                None => UNKNOWN,
            };
            self.adjust(mark, rt, self_type)?;
            let mut head = [0u8; NAME + 16];
            head[0] = b'(';
            head[1..1 + name_length].copy_from_slice(&name[..name_length]);
            head[1 + name_length] = b' ';
            self.out.insert(mark, &head[..2 + name_length])?;
            let rest_ty = self.after_self(e.ty)?;
            self.arguments(first, rest_ty, true)?;
            self.write(b")")?;
            return Ok(e.extra);
        }
        if m == b"clone" && first == NO_NODE && rt != UNKNOWN {
            if self.tys.is(&mut self.system, rt, b"lease") {
                self.out.insert(mark, b"(copy (deref ")?;
                self.write(b"))")?;
                return Ok(b);
            }
            self.out.insert(mark, b"(copy ")?;
            self.write(b")")?;
            return Ok(rt);
        }
        if builtin(h.get()) {
            if let Some(t) = self.std_form(mark, rt, b, m, first)? {
                return Ok(t);
            }
            let value = self.is_slice_type(rt)?;
            return self.std_method(mark, b, m, first, want, value);
        }
        let mut q = [0u8; NAME];
        let ql = if h.length > 0 && h.bytes[0] != b'(' && !h.get().contains(&b'.') {
            self.qualify_method_type(h.get(), &mut q)?
        } else {
            0
        };
        let mut head = [0u8; NAME + 16];
        let mut hw = TextBuf::new(&mut head);
        put(&mut hw, b"(");
        if ql > 0 {
            put(&mut hw, &q[..ql]);
        } else {
            put(&mut hw, h.get());
        }
        put(&mut hw, b".");
        put(&mut hw, m);
        put(&mut hw, b" ");
        let hl = hw.len();
        self.out.insert(mark, &head[..hl])?;
        let mut at = first;
        while at != NO_NODE {
            self.write(b" ")?;
            self.expression(at, UNKNOWN)?;
            at = self.next(at)?;
        }
        self.write(b")")?;
        Ok(UNKNOWN)
    }

    fn moved_impl_name(&mut self, fname: &[u8], out: &mut [u8; NAME]) -> Result<usize, Problem> {
        if fname.is_empty()
            || !fname[0].is_ascii_uppercase()
            || fname.len() + 2 > NAME
            || self.marked(b"d/", fname)?
        {
            return Ok(0);
        }
        let dot = match last_dot(fname) {
            Some(d) => d,
            None => return Ok(0),
        };
        let type_name = &fname[..dot];
        if type_name.is_empty() || type_name.contains(&b'.') {
            return Ok(0);
        }
        let mut ok = [0u8; NAME];
        ok[..2].copy_from_slice(b"o/");
        ok[2..2 + fname.len()].copy_from_slice(fname);
        let oe = self.scope.item(&mut self.system, &ok[..2 + fname.len()])?;
        if oe.item != Item::Value || oe.ty == UNKNOWN {
            return Ok(0);
        }
        let mo = self.text(oe.ty);
        if mo.length == 0 || mo.get() == &self.module[..self.module_length] {
            return Ok(0);
        }
        if !self.marked(b"d/", type_name)? {
            let mut lk = [0u8; NAME];
            lk[..2].copy_from_slice(b"L/");
            lk[2..2 + type_name.len()].copy_from_slice(type_name);
            let le = self
                .scope
                .item(&mut self.system, &lk[..2 + type_name.len()])?;
            if le.item == Item::Value && le.ty != UNKNOWN && self.text(le.ty).get() == mo.get() {
                return Ok(0);
            }
            lk[..2].copy_from_slice(b"o/");
            let te = self
                .scope
                .item(&mut self.system, &lk[..2 + type_name.len()])?;
            if te.item == Item::Value && te.ty != UNKNOWN && self.text(te.ty).get() == mo.get() {
                return Ok(0);
            }
        }
        if mo.length + 1 + fname.len() > NAME {
            return Ok(0);
        }
        out[..mo.length].copy_from_slice(mo.get());
        out[mo.length] = b'.';
        out[mo.length + 1..mo.length + 1 + fname.len()].copy_from_slice(fname);
        let fl = mo.length + 1 + fname.len();
        self.import_qualified_item(mo.get(), fname, &out[..fl])?;
        Ok(fl)
    }

    fn positional(&mut self, first: u32, fields: Ty) -> Result<(), Problem> {
        let x = self.text(fields);
        self.write(b"{")?;
        let mut at = first;
        let mut k = 0;
        while at != NO_NODE {
            if k > 0 {
                self.write(b", ")?;
            }
            self.write(b":")?;
            self.number(k as u64)?;
            self.write(b" ")?;
            let want = match element(x.get(), 2 * k + 1) {
                Some((a, b)) => {
                    let mut part = [0u8; TYPE];
                    part[..b - a].copy_from_slice(&x.get()[a..b]);
                    self.tys.intern(&mut self.system, &part[..b - a])?
                }
                None => UNKNOWN,
            };
            let arg_mark = self.out.mark();
            let got = self.expression(at, want)?;
            if want != UNKNOWN
                && self.tys.is(&mut self.system, want, b"option")
                && self.tys.is(&mut self.system, got, b"lease")
            {
                let want_inner = self.tys.element(&mut self.system, want, 1)?;
                let got_inner = self.tys.element(&mut self.system, got, 2)?;
                if self.tys.is(&mut self.system, want_inner, b"lease")
                    && self.tys.is(&mut self.system, got_inner, b"option")
                {
                    let mut v = [0u8; NAME];
                    let vl = self.fresh(b"r", &mut v);
                    let mut head = [0u8; NAME + 16];
                    let mut hw = TextBuf::new(&mut head);
                    put(&mut hw, b"(if-some [");
                    put(&mut hw, &v[..vl]);
                    put(&mut hw, b" ");
                    let hl = hw.len();
                    self.out.insert(arg_mark, &head[..hl])?;
                    self.write(b"] (make ")?;
                    self.write_type(want)?;
                    self.write(b" ")?;
                    self.write(&v[..vl])?;
                    self.write(b") (make ")?;
                    self.write_type(want)?;
                    self.write(b"))")?;
                }
            }
            at = self.next(at)?;
            k += 1;
        }
        self.write(b"}")
    }

    fn result_case(&mut self, case: &[u8], first: u32, want: Ty) -> Result<Ty, Problem> {
        let known = want != UNKNOWN && self.tys.is(&mut self.system, want, b"result");
        let slot = if case == b"Ok" { 1 } else { 2 };
        let inner = if known {
            self.tys.element(&mut self.system, want, slot)?
        } else {
            UNKNOWN
        };
        self.write(b"(make ")?;
        if known {
            self.write_type(want)?;
        } else {
            self.write(b"(result _ _)")?;
        }
        self.write(if case == b"Ok" { b" [:ok " } else { b" [:err " })?;
        let et = self.expression(first, inner)?;
        self.write(b"])")?;
        if known {
            return Ok(want);
        }
        if et != UNKNOWN {
            let et = if et == self.integer {
                self.tys.i32_
            } else {
                et
            };
            let ex = self.text(et);
            let mut out = [0u8; TYPE];
            let mut w = TextBuf::new(&mut out);
            if case == b"Ok" {
                put(&mut w, b"(result ");
                put(&mut w, ex.get());
                put(&mut w, b" _)");
            } else {
                put(&mut w, b"(result _ ");
                put(&mut w, ex.get());
                put(&mut w, b")");
            }
            let ol = w.len();
            return self.tys.intern(&mut self.system, &out[..ol]);
        }
        Ok(UNKNOWN)
    }

    fn volatile_access(
        &mut self,
        mark: u64,
        pt: Ty,
        write: bool,
        value: u32,
    ) -> Result<Ty, Problem> {
        let r = self.resolve(pt)?;
        if !self.tys.is(&mut self.system, r, b"ptr") {
            self.outside(&[
                b"`read_volatile`/`write_volatile` of a value that is not a raw pointer",
            ]);
            return Ok(UNKNOWN);
        }
        let t = self.tys.element(&mut self.system, r, 1)?;
        let x = self.text(t);
        let mut head = [0u8; TYPE + 48];
        let mut w = TextBuf::new(&mut head);
        put(
            &mut w,
            if write {
                b"(vreset! (cast (ptr (volatile " as &[u8]
            } else {
                b"(deref (deref (cast (ptr (volatile "
            },
        );
        put(&mut w, x.get());
        put(&mut w, b")) ");
        let hl = w.len();
        self.out.insert(mark, &head[..hl])?;
        if write {
            self.write(b") ")?;
            self.expression(value, t)?;
            self.write(b")")?;
            return Ok(self.tys.unit);
        }
        self.write(b")))")?;
        Ok(t)
    }
}

pub(super) fn library_function(name: &[u8], module: &[u8], forms: &[&[u8]]) -> Option<usize> {
    let mut k = 0;
    while k < forms.len() {
        let f = forms[k];
        if name.ends_with(f) {
            let rest = &name[..name.len() - f.len()];
            let mut tail = rest;
            if tail.starts_with(b"core.") {
                tail = &tail[5..];
            } else if tail.starts_with(b"std.") {
                tail = &tail[4..];
            }
            let in_module = tail.len() == module.len() + 1
                && tail.starts_with(module)
                && tail[module.len()] == b'.';
            if rest.is_empty() || in_module {
                return Some(k);
            }
        }
        k += 1;
    }
    None
}
