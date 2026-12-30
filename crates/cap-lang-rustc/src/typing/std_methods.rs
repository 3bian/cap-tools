// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::text::text_buf::TextBuf;

use crate::problem::Problem;
use crate::scope::item::Item;
use crate::tys::{TYPE, Ty, UNKNOWN, element, put};

use super::{NAME, Typing, last_dot, library_signature};

enum Std {
    Same,
    Bool,
    Usize,
    U32,
    OptionSame,
    Element,
    Unsigned,
    Lease,
    Unknown,
}

impl Typing {
    pub(super) fn std_form(
        &mut self,
        mark: u64,
        rt: Ty,
        b: Ty,
        m: &[u8],
        first: u32,
    ) -> Result<Option<Ty>, Problem> {
        let h = self.head_of(b);
        let head = h.get();
        let r = self.resolve(rt)?;
        let lease = self.tys.is(&mut self.system, r, b"lease");
        let mut place = [0u8; 2048];
        let mut copy = [0u8; 2048];
        let wl = self.out.since(mark).len();
        if wl + 8 > place.len() {
            return Ok(None);
        }
        copy[..wl].copy_from_slice(self.out.since(mark));
        let written = &copy[..wl];
        let mut w = TextBuf::new(&mut place);
        if lease {
            put(&mut w, b"(deref ");
        }
        put(&mut w, written);
        if lease {
            put(&mut w, b")");
        }
        let pl = w.len();
        let p = &place[..pl];
        let bool_ = self.tys.bool_;
        match (head, m) {
            (b"option", b"unwrap") | (b"option", b"expect") => {
                let mut v = [0u8; NAME];
                let vl = self.fresh(b"v", &mut v);
                let element = self.tys.element(&mut self.system, b, 1)?;
                self.out.truncate(mark);
                self.write(b"(if-some [")?;
                self.write(&v[..vl])?;
                self.write(b" ")?;
                self.write(p)?;
                self.write(b"] ")?;
                self.write(&v[..vl])?;
                self.write(b" (panic {:mode :unwind} ")?;
                if m == b"expect" && first != NO_NODE {
                    self.expression(first, UNKNOWN)?;
                } else {
                    self.write(b"\"called Option::unwrap on None\"")?;
                }
                self.write(b"))")?;
                Ok(Some(element))
            }
            (b"option", b"unwrap_or_else") => {
                let mut v = [0u8; NAME];
                let vl = self.fresh(b"v", &mut v);
                let element = self.tys.element(&mut self.system, b, 1)?;
                self.out.truncate(mark);
                self.write(b"(if-some [")?;
                self.write(&v[..vl])?;
                self.write(b" ")?;
                self.write(p)?;
                self.write(b"] ")?;
                self.write(&v[..vl])?;
                self.write(b" (")?;
                self.expression(first, UNKNOWN)?;
                self.write(b"))")?;
                Ok(Some(element))
            }
            (b"option", b"map") => {
                let mut v = [0u8; NAME];
                let vl = self.fresh(b"v", &mut v);
                let element = self.tys.element(&mut self.system, b, 1)?;
                self.out.truncate(mark);
                self.write(b"(if-some [")?;
                self.write(&v[..vl])?;
                self.write(b" ")?;
                self.write(p)?;
                self.write(b"] ")?;
                let cm = self.out.mark();
                self.write(b"(")?;
                let ft = self.expression(first, UNKNOWN)?;
                self.write(b" ")?;
                self.write(&v[..vl])?;
                self.write(b")")?;
                let mut out_ty = UNKNOWN;
                if ft != UNKNOWN {
                    let r = self.resolve(ft)?;
                    if self.tys.is(&mut self.system, r, b"closure")
                        || self.tys.is(&mut self.system, r, b"fn")
                    {
                        out_ty = self.tys.element(&mut self.system, r, 2)?;
                    }
                }
                if out_ty == UNKNOWN {
                    out_ty = element;
                }
                let opt = self.tys.wrap(&mut self.system, b"option", out_ty, b"")?;
                let ox = self.text(opt);
                let mut lead = [0u8; TYPE + 8];
                let mut lw = TextBuf::new(&mut lead);
                put(&mut lw, b"(make ");
                put(&mut lw, if ox.length == 0 {
                    b"(option _)"
                } else {
                    ox.get()
                });
                put(&mut lw, b" ");
                let ll = lw.len();
                self.out.insert(cm, &lead[..ll])?;
                self.write(b") (make ")?;
                self.write(if ox.length == 0 {
                    b"(option _)"
                } else {
                    ox.get()
                })?;
                self.write(b"))")?;
                Ok(Some(opt))
            }
            (b"option", b"and_then") => {
                let mut v = [0u8; NAME];
                let vl = self.fresh(b"v", &mut v);
                self.out.truncate(mark);
                self.write(b"(if-some [")?;
                self.write(&v[..vl])?;
                self.write(b" ")?;
                self.write(p)?;
                self.write(b"] (")?;
                let ft = self.expression(first, UNKNOWN)?;
                self.write(b" ")?;
                self.write(&v[..vl])?;
                self.write(b") ")?;
                let mut out_opt = UNKNOWN;
                if ft != UNKNOWN {
                    let r = self.resolve(ft)?;
                    if self.tys.is(&mut self.system, r, b"closure")
                        || self.tys.is(&mut self.system, r, b"fn")
                    {
                        out_opt = self.tys.element(&mut self.system, r, 2)?;
                    }
                }
                if out_opt == UNKNOWN {
                    out_opt = b;
                }
                self.write(b"(make ")?;
                self.write_type(out_opt)?;
                self.write(b"))")?;
                Ok(Some(out_opt))
            }
            (b"option", b"or") if first != NO_NODE => {
                let mut v = [0u8; NAME];
                let vl = self.fresh(b"v", &mut v);
                self.out.truncate(mark);
                self.write(b"(if-some [")?;
                self.write(&v[..vl])?;
                self.write(b" ")?;
                self.write(p)?;
                self.write(b"] (make ")?;
                self.write_type(b)?;
                self.write(b" ")?;
                self.write(&v[..vl])?;
                self.write(b") ")?;
                self.expression(first, b)?;
                self.write(b")")?;
                Ok(Some(b))
            }
            (b"result", b"unwrap_or_else") => {
                let mut v = [0u8; NAME];
                let vl = self.fresh(b"r", &mut v);
                let element = self.tys.element(&mut self.system, b, 1)?;
                self.out.truncate(mark);
                self.write(b"(let [")?;
                self.write(&v[..vl])?;
                self.write(b" (the ")?;
                self.write_type(b)?;
                self.write(b" ")?;
                self.write(p)?;
                self.write(b")] (if (eq (tag ")?;
                self.write(&v[..vl])?;
                self.write(b") :ok) (field ")?;
                self.write(&v[..vl])?;
                self.write(b" ok.0) (")?;
                self.expression(first, UNKNOWN)?;
                self.write(b" (field ")?;
                self.write(&v[..vl])?;
                self.write(b" err.0))))")?;
                Ok(Some(element))
            }
            (b"result", b"unwrap") | (b"result", b"expect") => {
                let mut v = [0u8; NAME];
                let vl = self.fresh(b"r", &mut v);
                let element = self.tys.element(&mut self.system, b, 1)?;
                self.out.truncate(mark);
                self.write(b"(let [")?;
                self.write(&v[..vl])?;
                self.write(b" (the ")?;
                self.write_type(b)?;
                self.write(b" ")?;
                self.write(p)?;
                self.write(b")] (if (eq (tag ")?;
                self.write(&v[..vl])?;
                self.write(b") :ok) (field ")?;
                self.write(&v[..vl])?;
                self.write(b" ok.0) (panic {:mode :unwind} ")?;
                if m == b"expect" && first != NO_NODE {
                    self.expression(first, UNKNOWN)?;
                } else {
                    self.write(b"\"called Result::unwrap on Err\"")?;
                }
                self.write(b")))")?;
                Ok(Some(element))
            }
            (b"pinned", b"as_ref")
            | (b"pinned", b"as_mut")
            | (b"pinned", b"get_ref")
            | (b"pinned", b"get_mut")
            | (b"pinned", b"into_inner") => {
                let inner = self.tys.element(&mut self.system, b, 1)?;
                self.out.truncate(mark);
                self.write(b"(pin-project ")?;
                self.write(p)?;
                self.write(b")")?;
                Ok(Some(inner))
            }
            (b"uninit", b"assume_init") => {
                let inner = self.tys.element(&mut self.system, b, 1)?;
                self.out.truncate(mark);
                self.write(b"(the ")?;
                self.write_type(inner)?;
                self.write(b" ")?;
                self.write(p)?;
                self.write(b")")?;
                Ok(Some(inner))
            }
            (b"uninit", b"write") => {
                let inner = self.tys.element(&mut self.system, b, 1)?;
                self.out.truncate(mark);
                self.write(b"(begin (set! ")?;
                self.write(p)?;
                self.write(b" ")?;
                self.expression(first, inner)?;
                self.write(b") (borrow-mut ")?;
                self.write(p)?;
                self.write(b"))")?;
                let lw = self
                    .tys
                    .wrap(&mut self.system, b"lease write", inner, b"")?;
                Ok(Some(lw))
            }
            (b"cell", b"get") => {
                let inner = self.tys.element(&mut self.system, b, 1)?;
                self.out.truncate(mark);
                self.write(b"(deref ")?;
                self.write(p)?;
                self.write(b")")?;
                Ok(Some(inner))
            }
            (b"cell", b"set") => {
                let inner = self.tys.element(&mut self.system, b, 1)?;
                self.out.truncate(mark);
                self.write(b"(set! ")?;
                self.write(p)?;
                self.write(b" ")?;
                self.expression(first, inner)?;
                self.write(b")")?;
                Ok(Some(self.tys.unit))
            }
            (b"option", b"is_none") => {
                self.out.truncate(mark);
                self.write(b"(not (some? ")?;
                self.write(p)?;
                self.write(b"))")?;
                Ok(Some(bool_))
            }
            (b"option", b"unwrap_or") => {
                let mut v = [0u8; NAME];
                let vl = self.fresh(b"v", &mut v);
                let element = self.tys.element(&mut self.system, b, 1)?;
                self.out.truncate(mark);
                self.write(b"(if-some [")?;
                self.write(&v[..vl])?;
                self.write(b" ")?;
                self.write(p)?;
                self.write(b"] ")?;
                self.write(&v[..vl])?;
                self.write(b" ")?;
                self.expression(first, element)?;
                self.write(b")")?;
                Ok(Some(element))
            }
            (b"option", b"unwrap_or_default") => {
                let element = self.tys.element(&mut self.system, b, 1)?;
                let e = self.resolve(element)?;
                let default: &[u8] = if e == self.tys.bool_ {
                    b"false"
                } else if self.is_integer(e) {
                    b"0"
                } else {
                    return Ok(None);
                };
                let mut v = [0u8; NAME];
                let vl = self.fresh(b"v", &mut v);
                self.out.truncate(mark);
                self.write(b"(if-some [")?;
                self.write(&v[..vl])?;
                self.write(b" ")?;
                self.write(p)?;
                self.write(b"] ")?;
                self.write(&v[..vl])?;
                self.write(b" (the ")?;
                self.write_type(element)?;
                self.write(b" ")?;
                self.write(default)?;
                self.write(b"))")?;
                Ok(Some(element))
            }
            (b"result", b"unwrap_or") => {
                let mut v = [0u8; NAME];
                let vl = self.fresh(b"r", &mut v);
                let element = self.tys.element(&mut self.system, b, 1)?;
                self.out.truncate(mark);
                self.write(b"(let [")?;
                self.write(&v[..vl])?;
                self.write(b" (the ")?;
                self.write_type(b)?;
                self.write(b" ")?;
                self.write(p)?;
                self.write(b")] (if (eq (tag ")?;
                self.write(&v[..vl])?;
                self.write(b") :ok) (field ")?;
                self.write(&v[..vl])?;
                self.write(b" ok.0) ")?;
                self.expression(first, element)?;
                self.write(b"))")?;
                Ok(Some(element))
            }
            (b"option", b"ok_or") => {
                let element = self.tys.element(&mut self.system, b, 1)?;
                if element == UNKNOWN {
                    return Ok(None);
                }
                let mut v = [0u8; NAME];
                let vl = self.fresh(b"v", &mut v);
                self.out.truncate(mark);
                self.write(b"(if-some [")?;
                self.write(&v[..vl])?;
                self.write(b" ")?;
                self.write(p)?;
                self.write(b"] ")?;
                let at = self.out.mark();
                let e = self.expression(first, UNKNOWN)?;
                if e == UNKNOWN {
                    self.out.truncate(mark);
                    self.write(written)?;
                    return Ok(None);
                }
                let t = self.text(element);
                let et = self.text(e);
                let mut rt = [0u8; TYPE];
                let mut w = TextBuf::new(&mut rt);
                put(&mut w, b"(result ");
                put(&mut w, t.get());
                put(&mut w, b" ");
                put(&mut w, et.get());
                put(&mut w, b")");
                let rl = w.len();
                let result = self.tys.intern(&mut self.system, &rt[..rl])?;
                let mut q = [0u8; TYPE];
                let ql = self.qualified(&rt[..rl], &mut q)?;
                let mut head = [0u8; 2 * TYPE + NAME + 32];
                let mut w = TextBuf::new(&mut head);
                put(&mut w, b"(make ");
                put(&mut w, &q[..ql]);
                put(&mut w, b" [:ok ");
                put(&mut w, &v[..vl]);
                put(&mut w, b"]) (make ");
                put(&mut w, &q[..ql]);
                put(&mut w, b" [:err ");
                let hl = w.len();
                self.out.insert(at, &head[..hl])?;
                self.write(b"]))")?;
                Ok(Some(result))
            }
            (b"option", b"as_mut") | (b"option", b"as_ref") => {
                let is_mut = m == b"as_mut";
                self.out.truncate(mark);
                self.write(if is_mut { b"(borrow-mut " } else { b"(borrow " })?;
                self.write(p)?;
                self.write(b")")?;
                let mut t = [0u8; TYPE];
                let mut w = TextBuf::new(&mut t);
                put(&mut w, if is_mut {
                    b"(lease write "
                } else {
                    b"(lease read "
                });
                let bt = self.text(b);
                put(&mut w, bt.get());
                put(&mut w, b")");
                let tl = w.len();
                Ok(Some(self.tys.intern(&mut self.system, &t[..tl])?))
            }
            (b"option", b"flatten") => {
                let inner = self.tys.element(&mut self.system, b, 1)?;
                let mut v = [0u8; NAME];
                let vl = self.fresh(b"f", &mut v);
                self.out.truncate(mark);
                self.write(b"(if-some [")?;
                self.write(&v[..vl])?;
                self.write(b" ")?;
                self.write(p)?;
                self.write(b"] ")?;
                self.write(&v[..vl])?;
                self.write(b" (make ")?;
                self.write_type(inner)?;
                self.write(b"))")?;
                Ok(Some(inner))
            }
            (b"option", b"take") => {
                let mut v = [0u8; NAME];
                let vl = self.fresh(b"t", &mut v);
                self.out.truncate(mark);
                self.write(b"(let [")?;
                self.write(&v[..vl])?;
                self.write(b" (the ")?;
                self.write_type(b)?;
                self.write(b" ")?;
                self.write(p)?;
                self.write(b")] (set! ")?;
                self.write(p)?;
                self.write(b" (make ")?;
                self.write_type(b)?;
                self.write(b")) ")?;
                self.write(&v[..vl])?;
                self.write(b")")?;
                Ok(Some(b))
            }
            (b"result", b"is_ok") | (b"result", b"is_err") => {
                self.out.truncate(mark);
                self.write(b"(eq (tag ")?;
                self.write(p)?;
                self.write(if m == b"is_ok" { b") :ok)" } else { b") :err)" })?;
                Ok(Some(bool_))
            }
            (b"result", b"unwrap_or_default") => {
                let element = self.tys.element(&mut self.system, b, 1)?;
                let e = self.resolve(element)?;
                let default: &[u8] = if e == self.tys.bool_ {
                    b"false"
                } else if self.is_integer(e) {
                    b"0"
                } else {
                    return Ok(None);
                };
                let mut v = [0u8; NAME];
                let vl = self.fresh(b"r", &mut v);
                self.out.truncate(mark);
                self.write(b"(let [")?;
                self.write(&v[..vl])?;
                self.write(b" (the ")?;
                self.write_type(b)?;
                self.write(b" ")?;
                self.write(p)?;
                self.write(b")] (if (eq (tag ")?;
                self.write(&v[..vl])?;
                self.write(b") :ok) (field ")?;
                self.write(&v[..vl])?;
                self.write(b" ok.0) (the ")?;
                self.write_type(element)?;
                self.write(b" ")?;
                self.write(default)?;
                self.write(b")))")?;
                Ok(Some(element))
            }
            (b"result", b"ok") | (b"result", b"err") => {
                let case: &[u8] = if m == b"ok" { b"ok" } else { b"err" };
                let mut v = [0u8; NAME];
                let vl = self.fresh(b"r", &mut v);
                let element =
                    self.tys
                        .element(&mut self.system, b, if m == b"ok" { 1 } else { 2 })?;
                let option = self.tys.wrap(&mut self.system, b"option", element, b"")?;
                self.out.truncate(mark);
                self.write(b"(let [")?;
                self.write(&v[..vl])?;
                self.write(b" (the ")?;
                self.write_type(b)?;
                self.write(b" ")?;
                self.write(p)?;
                self.write(b")] (if (eq (tag ")?;
                self.write(&v[..vl])?;
                self.write(b") :")?;
                self.write(case)?;
                self.write(b") (make ")?;
                self.write_type(option)?;
                self.write(b" (field ")?;
                self.write(&v[..vl])?;
                self.write(b" ")?;
                self.write(case)?;
                self.write(b".0)) (make ")?;
                self.write_type(option)?;
                self.write(b")))")?;
                Ok(Some(option))
            }
            (b"slice", b"is_empty") | (b"slice-mut", b"is_empty") | (b"str", b"is_empty") => {
                self.out.insert(mark, b"(eq (count ")?;
                self.write(b") 0)")?;
                Ok(Some(bool_))
            }
            (b"array", b"is_empty") => {
                self.out.insert(mark, b"(eq (count (subslice ")?;
                self.write(b" 0)) 0)")?;
                Ok(Some(bool_))
            }
            (b"slice", b"copy_within")
            | (b"slice-mut", b"copy_within")
            | (b"array", b"copy_within") => {
                let element = self.tys.element(&mut self.system, b, 1)?;
                let e = self.text(element);
                let value = self.is_slice_type(rt)?;
                let range = first;
                let dest = self.next(range)?;
                let mut rh = [0u8; NAME];
                let rhl = self.head(range, &mut rh)?;
                let inclusive = &rh[..rhl] == b"range-inclusive";
                if e.get() != b"u8" || (!inclusive && &rh[..rhl] != b"range") || dest == NO_NODE {
                    return Ok(None);
                }
                let low = self.child(range, 1)?;
                let high = self.next(low)?;
                let usize_ = self.tys.usize_;
                self.out.truncate(mark);
                self.write(b"(rust/slice.copy_within ")?;
                self.library_use(b"rust/slice.copy_within")?;
                let _ = value;
                if head == b"array" {
                    if lease {
                        self.write(b"(subslice ")?;
                        self.write(written)?;
                        self.write(b" 0)")?;
                    } else {
                        self.write(b"(subslice (borrow-mut ")?;
                        self.write(written)?;
                        self.write(b") 0)")?;
                    }
                } else {
                    self.write(written)?;
                }
                self.write(b" ")?;
                self.expression(low, usize_)?;
                self.write(b" ")?;
                if inclusive {
                    self.write(b"(add.trap ")?;
                    self.expression(high, usize_)?;
                    self.write(b" 1)")?;
                } else {
                    self.expression(high, usize_)?;
                }
                self.write(b" ")?;
                self.expression(dest, usize_)?;
                self.write(b")")?;
                Ok(Some(self.tys.unit))
            }
            (b"slice", b"as_slice") | (b"slice-mut", b"as_slice") if first == NO_NODE => {
                let elem = self.tys.element(&mut self.system, b, 1)?;
                if elem != UNKNOWN {
                    let s = self.tys.wrap(&mut self.system, b"slice", elem, b"")?;
                    self.out.truncate(mark);
                    self.write(b"(subslice ")?;
                    self.write(p)?;
                    self.write(b" 0)")?;
                    return Ok(Some(s));
                }
                Ok(None)
            }
            (b"array", b"as_slice") if first == NO_NODE => {
                let elem = self.tys.element(&mut self.system, b, 1)?;
                if elem != UNKNOWN {
                    let s = self.tys.wrap(&mut self.system, b"slice", elem, b"")?;
                    self.out.truncate(mark);
                    self.write(b"(subslice ")?;
                    if p.starts_with(b"(borrow ") && p[p.len() - 1] == b')' {
                        self.write(&p[8..p.len() - 1])?;
                    } else {
                        self.write(p)?;
                    }
                    self.write(b" 0)")?;
                    return Ok(Some(s));
                }
                Ok(None)
            }
            (b"slice", b"copy_from_slice") | (b"slice-mut", b"copy_from_slice")
                if first != NO_NODE =>
            {
                let elem = self.tys.element(&mut self.system, b, 1)?;
                if elem != UNKNOWN && self.text(elem).get() != b"u8" {
                    let src_ty = self.tys.wrap(&mut self.system, b"slice", elem, b"")?;
                    let mut dv = [0u8; NAME];
                    let dvl = self.fresh(b"d", &mut dv);
                    let mut sv = [0u8; NAME];
                    let svl = self.fresh(b"s", &mut sv);
                    let mut iv = [0u8; NAME];
                    let ivl = self.fresh(b"i", &mut iv);
                    self.out.truncate(mark);
                    self.write(b"(let [")?;
                    self.write(&dv[..dvl])?;
                    self.write(b" ")?;
                    self.write(p)?;
                    self.write(b", ")?;
                    self.write(&sv[..svl])?;
                    self.write(b" ")?;
                    self.expression(first, src_ty)?;
                    self.write(b", ^:mut ")?;
                    self.write(&iv[..ivl])?;
                    self.write(b" (the usize 0)] (while (lt ")?;
                    self.write(&iv[..ivl])?;
                    self.write(b" (count ")?;
                    self.write(&dv[..dvl])?;
                    self.write(b")) (set! (index ")?;
                    self.write(&dv[..dvl])?;
                    self.write(b" ")?;
                    self.write(&iv[..ivl])?;
                    self.write(b") (index ")?;
                    self.write(&sv[..svl])?;
                    self.write(b" ")?;
                    self.write(&iv[..ivl])?;
                    self.write(b")) (set! ")?;
                    self.write(&iv[..ivl])?;
                    self.write(b" (add.trap ")?;
                    self.write(&iv[..ivl])?;
                    self.write(b" 1))))")?;
                    return Ok(Some(self.tys.unit));
                }
                Ok(None)
            }
            (b"slice", b"contains") | (b"slice-mut", b"contains") if first != NO_NODE => {
                let elem = self.tys.element(&mut self.system, b, 1)?;
                let er = self.resolve(elem)?;
                let is_u8 = self.text(er).get() == b"u8";
                let is_u8_slice = self.tys.is(&mut self.system, er, b"slice") && {
                    let ee = self.tys.element(&mut self.system, er, 1)?;
                    self.text(ee).get() == b"u8"
                };
                if elem != UNKNOWN && !is_u8 {
                    let mut sv = [0u8; NAME];
                    let svl = self.fresh(b"s", &mut sv);
                    let mut iv = [0u8; NAME];
                    let ivl = self.fresh(b"i", &mut iv);
                    let mut fv = [0u8; NAME];
                    let fvl = self.fresh(b"f", &mut fv);
                    let mut tv = [0u8; NAME];
                    let tvl = self.fresh(b"t", &mut tv);
                    let target_ty = if is_u8_slice {
                        self.tys.intern(&mut self.system, b"(slice u8)")?
                    } else {
                        elem
                    };
                    let mut stripped = false;
                    let target = if self.node(first)?.kind == Kind::List {
                        let mut ah = [0u8; NAME];
                        let ahl = self.head(first, &mut ah)?;
                        if &ah[..ahl] == b"borrow" {
                            stripped = true;
                            self.child(first, 1)?
                        } else {
                            first
                        }
                    } else {
                        first
                    };
                    self.out.truncate(mark);
                    self.write(b"(let [")?;
                    self.write(&sv[..svl])?;
                    self.write(b" ")?;
                    self.write(p)?;
                    self.write(b", ")?;
                    self.write(&tv[..tvl])?;
                    self.write(b" ")?;
                    let tmark = self.out.mark();
                    let tt = self.expression(target, target_ty)?;
                    if !is_u8_slice
                        && !stripped
                        && tt != UNKNOWN
                        && self.tys.is(&mut self.system, tt, b"lease")
                    {
                        self.out.insert(tmark, b"(deref ")?;
                        self.write(b")")?;
                    }
                    self.write(b", ^:mut ")?;
                    self.write(&iv[..ivl])?;
                    self.write(b" (the usize 0), ^:mut ")?;
                    self.write(&fv[..fvl])?;
                    self.write(b" false] (while (if (not ")?;
                    self.write(&fv[..fvl])?;
                    self.write(b") (lt ")?;
                    self.write(&iv[..ivl])?;
                    self.write(b" (count ")?;
                    self.write(&sv[..svl])?;
                    self.write(b")) false) (if (")?;
                    self.write(if is_u8_slice { b"rust/slice.eq" } else { b"eq" })?;
                    self.write(b" (index ")?;
                    self.write(&sv[..svl])?;
                    self.write(b" ")?;
                    self.write(&iv[..ivl])?;
                    self.write(b") ")?;
                    self.write(&tv[..tvl])?;
                    self.write(b") (set! ")?;
                    self.write(&fv[..fvl])?;
                    self.write(b" true)) (set! ")?;
                    self.write(&iv[..ivl])?;
                    self.write(b" (add.trap ")?;
                    self.write(&iv[..ivl])?;
                    self.write(b" 1))) ")?;
                    self.write(&fv[..fvl])?;
                    self.write(b")")?;
                    if is_u8_slice {
                        self.library_use(b"rust/slice.eq")?;
                    }
                    return Ok(Some(bool_));
                }
                Ok(None)
            }
            (b"range", b"contains") => {
                let mut range = [0u8; 2048];
                let rl = written.len();
                range[..rl].copy_from_slice(written);
                let text = &range[..rl];
                let inclusive = text.starts_with(b"(range-inclusive ");
                let skip = if inclusive {
                    17
                } else if text.starts_with(b"(range ") {
                    7
                } else {
                    return Ok(None);
                };
                let inner = &text[skip..rl - 1];
                let mut depth = 0;
                let mut split = 0;
                let mut i = 0;
                if inner.first() == Some(&b'#') {
                    while i < inner.len() && inner[i] != b' ' {
                        i += 1;
                    }
                    if i < inner.len() {
                        i += 1;
                    }
                }
                while i < inner.len() {
                    match inner[i] {
                        b'(' | b'[' | b'{' => depth += 1,
                        b')' | b']' | b'}' => depth -= 1,
                        b' ' if depth == 0 && split == 0 => split = i,
                        _ => {}
                    }
                    i += 1;
                }
                if split == 0 {
                    return Ok(None);
                }
                let mut v = [0u8; NAME];
                let vl = self.fresh(b"x", &mut v);
                let mut element = self.tys.element(&mut self.system, b, 1)?;
                self.out.truncate(mark);
                let am = self.out.mark();
                let at = self.expression(first, UNKNOWN)?;
                let mut arg = [0u8; 2048];
                let al = {
                    let t = self.out.since(am);
                    if t.len() > arg.len() {
                        return Err(Problem::Full);
                    }
                    arg[..t.len()].copy_from_slice(t);
                    t.len()
                };
                self.out.truncate(am);
                let ar = self.resolve(at)?;
                if self.tys.is(&mut self.system, ar, b"lease") {
                    let inner = self.tys.element(&mut self.system, ar, 2)?;
                    let ir = self.resolve(inner)?;
                    if self.is_integer(ir) {
                        element = inner;
                    }
                }
                self.write(b"(let [")?;
                self.write(&v[..vl])?;
                self.write(b" (the ")?;
                self.write_type(element)?;
                self.write(b" (deref ")?;
                self.write(&arg[..al])?;
                self.write(b"))] (if (ge ")?;
                self.write(&v[..vl])?;
                self.write(b" ")?;
                self.write(&inner[..split])?;
                self.write(if inclusive { b") (le " } else { b") (lt " })?;
                self.write(&v[..vl])?;
                self.write(b" ")?;
                self.write(&inner[split + 1..])?;
                self.write(b") false))")?;
                Ok(Some(bool_))
            }
            (b"slice", b"swap") | (b"slice-mut", b"swap") | (b"array", b"swap") => {
                let j = self.next(first)?;
                let mut names = [[0u8; NAME]; 3];
                let mut lengths = [0usize; 3];
                let mut k = 0;
                while k < 3 {
                    let mut v = [0u8; NAME];
                    lengths[k] = self.fresh(b"s", &mut v);
                    names[k] = v;
                    k += 1;
                }
                let element = self.tys.element(&mut self.system, b, 1)?;
                let usize_ = self.tys.usize_;
                let mut target = [0u8; 2048];
                let tl = written.len();
                target[..tl].copy_from_slice(written);
                self.out.truncate(mark);
                let i_ = &names[0][..lengths[0]];
                let j_ = &names[1][..lengths[1]];
                let t_ = &names[2][..lengths[2]];
                let place = &target[..tl];
                self.write(b"(let [")?;
                self.write(i_)?;
                self.write(b" (the usize ")?;
                self.expression(first, usize_)?;
                self.write(b"), ")?;
                self.write(j_)?;
                self.write(b" (the usize ")?;
                self.expression(j, usize_)?;
                self.write(b"), ")?;
                self.write(t_)?;
                self.write(b" (the ")?;
                self.write_type(element)?;
                self.write(b" (index ")?;
                self.write(place)?;
                self.write(b" ")?;
                self.write(i_)?;
                self.write(b"))] (set! (index ")?;
                self.write(place)?;
                self.write(b" ")?;
                self.write(i_)?;
                self.write(b") (index ")?;
                self.write(place)?;
                self.write(b" ")?;
                self.write(j_)?;
                self.write(b")) (set! (index ")?;
                self.write(place)?;
                self.write(b" ")?;
                self.write(j_)?;
                self.write(b") ")?;
                self.write(t_)?;
                self.write(b"))")?;
                Ok(Some(self.tys.unit))
            }
            (b"result", b"map_err") => {
                let n = self.node(first)?;
                if n.kind != Kind::Symbol {
                    return Ok(None);
                }
                let mut f = [0u8; NAME];
                let mut fl = self.word(first, &mut f)?;
                if fl + 3 <= NAME {
                    let mut vk = [0u8; NAME + 4];
                    vk[..3].copy_from_slice(b"vc/");
                    vk[3..3 + fl].copy_from_slice(&f[..fl]);
                    let ve = self.scope.item(&mut self.system, &vk[..3 + fl])?;
                    if ve.item == Item::Value && ve.ty != UNKNOWN {
                        let vx = self.text(ve.ty);
                        let vl = vx.length.min(NAME);
                        f[..vl].copy_from_slice(&vx.get()[..vl]);
                        fl = vl;
                    }
                }
                let f = &f[..fl];
                let e = self.scope.item(&mut self.system, f)?;
                let mut case = false;
                let mut to = UNKNOWN;
                if e.item == Item::Function {
                    to = e.extra;
                } else if let Some(dot) = last_dot(f) {
                    let o = self.scope.item(&mut self.system, &f[..dot])?;
                    if o.item == Item::Variant {
                        case = true;
                        to = self.tys.intern(&mut self.system, &f[..dot])?;
                    }
                }
                if to == UNKNOWN {
                    return Ok(None);
                }
                let ok = self.tys.element(&mut self.system, b, 1)?;
                let x = self.text(ok);
                let y = self.text(to);
                let mut rt_text = [0u8; TYPE];
                let mut w = TextBuf::new(&mut rt_text);
                put(&mut w, b"(result ");
                put(&mut w, x.get());
                put(&mut w, b" ");
                put(&mut w, y.get());
                put(&mut w, b")");
                let rl = w.len();
                let result = self.tys.intern(&mut self.system, &rt_text[..rl])?;
                let mut v = [0u8; NAME];
                let vl = self.fresh(b"r", &mut v);
                self.out.truncate(mark);
                let r_ = &v[..vl];
                self.write(b"(let [")?;
                self.write(r_)?;
                self.write(b" (the ")?;
                self.write_type(b)?;
                self.write(b" ")?;
                self.write(p)?;
                self.write(b")] (if (eq (tag ")?;
                self.write(r_)?;
                self.write(b") :ok) (make ")?;
                self.write_type(result)?;
                self.write(b" [:ok (field ")?;
                self.write(r_)?;
                self.write(b" ok.0)]) (make ")?;
                self.write_type(result)?;
                self.write(b" [:err ")?;
                if case {
                    let dot = last_dot(f).unwrap_or(0);
                    self.write(b"(make ")?;
                    self.write(&f[..dot])?;
                    self.write(b" [:")?;
                    self.write(&f[dot + 1..])?;
                    self.write(b" {:0 (field ")?;
                    self.write(r_)?;
                    self.write(b" err.0)}])")?;
                } else {
                    self.write(b"(")?;
                    self.write(f)?;
                    self.write(b" (field ")?;
                    self.write(r_)?;
                    self.write(b" err.0))")?;
                }
                self.write(b"])))")?;
                Ok(Some(result))
            }
            (b"slice", b"as_bytes") if first == NO_NODE => Ok(Some(rt)),
            (b"array", b"len") => {
                let n = self.tys.element(&mut self.system, b, 2)?;
                let x = self.text(n);
                let mut digits = [0u8; 24];
                let dl = x.length;
                let mut numeric = dl > 0 && dl <= 24;
                if numeric {
                    digits[..dl].copy_from_slice(x.get());
                    let mut k = 0;
                    while k < dl {
                        if !digits[k].is_ascii_digit() {
                            numeric = false;
                            break;
                        }
                        k += 1;
                    }
                }
                if numeric {
                    self.out.truncate(mark);
                    self.write(&digits[..dl])?;
                } else {
                    self.out.insert(mark, b"(count (subslice ")?;
                    self.write(b" 0))")?;
                }
                Ok(Some(self.tys.usize_))
            }
            (b"array", _) => {
                let mutating = mutating_slice_method(m);
                if mutating && !lease {
                    self.out.insert(mark, b"(subslice (borrow-mut ")?;
                    self.write(b") 0)")?;
                } else {
                    self.out.insert(mark, b"(subslice ")?;
                    self.write(b" 0)")?;
                }
                let element = self.tys.element(&mut self.system, b, 1)?;
                let slice = self.tys.wrap(
                    &mut self.system,
                    if mutating { b"slice-mut" } else { b"slice" },
                    element,
                    b"",
                )?;
                if let Some(t) = self.std_form(mark, slice, slice, m, first)? {
                    return Ok(Some(t));
                }
                let t = self.std_method(mark, slice, m, first, UNKNOWN, true)?;
                Ok(Some(t))
            }
            _ => Ok(None),
        }
    }

    pub(super) fn std_method(
        &mut self,
        mark: u64,
        b: Ty,
        m: &[u8],
        first: u32,
        want: Ty,
        value: bool,
    ) -> Result<Ty, Problem> {
        let h = self.head_of(b);
        let integer = self.is_integer(b);
        let signed = integer && self.tys.integer(&mut self.system, b).1;
        let sequence = h.get() == b"slice"
            || h.get() == b"slice-mut"
            || h.get() == b"array"
            || h.get() == b"str";
        let form: &[u8] = if integer {
            integer_form(m, signed)
        } else if sequence && m == b"len" {
            b"count"
        } else if h.get() == b"option" && m == b"is_some" {
            b"some?"
        } else {
            b""
        };
        let mut head = [0u8; NAME + 16];
        let mut hw = TextBuf::new(&mut head);
        put(&mut hw, b"(");
        if !form.is_empty() {
            put(&mut hw, form);
        } else {
            put(&mut hw, b"rust/");
            let hn: &[u8] = if h.get() == b"slice-mut" {
                b"slice"
            } else if h.length == 0 {
                b"_"
            } else {
                h.get()
            };
            put(&mut hw, hn);
            if hn == b"slice" {
                let e = self.tys.element(&mut self.system, b, 1)?;
                let x = self.text(e);
                if x.get() != b"u8" {
                    put(&mut hw, b".");
                    let t = x.get();
                    let mut i = 0;
                    let mut gap = false;
                    let mut written = false;
                    while i < t.len() {
                        if t[i] == b'(' || t[i] == b')' || t[i] == b' ' {
                            gap = true;
                        } else {
                            if gap && written {
                                put(&mut hw, b"-");
                            }
                            gap = false;
                            written = true;
                            put(&mut hw, &t[i..i + 1]);
                        }
                        i += 1;
                    }
                }
            }
            put(&mut hw, b".");
            put(&mut hw, m);
        }
        let name_end = hw.len();
        put(&mut hw, b" ");
        let library = form.is_empty();
        let _ = value;
        let hl = hw.len();
        self.out.insert(mark, &head[..hl])?;
        if library {
            self.library_use(&head[1..name_end])?;
        }
        let mut lib = [0u8; NAME + 16];
        let mut lib_length = 0;
        if library && name_end > 6 && name_end - 6 <= lib.len() {
            lib_length = name_end - 6;
            lib[..lib_length].copy_from_slice(&head[6..name_end]);
        }
        let signature = if lib_length > 0 {
            library_signature(&lib[..lib_length])
        } else {
            None
        };
        let mut at = first;
        let mut k = 0;
        while at != NO_NODE {
            self.write(b" ")?;
            let am = self.out.mark();
            let mut wanted = if integer && form.ends_with(b".mask") {
                self.tys.intern(&mut self.system, b"u32")?
            } else if integer {
                b
            } else {
                UNKNOWN
            };
            if let Some((p, _)) = signature
                && let Some((x, y)) = element(p, 2 * (k + 1) + 1)
            {
                wanted = self.tys.intern(&mut self.system, &p[x..y])?;
            }
            k += 1;
            let _ = am;
            self.expression(at, wanted)?;
            at = self.next(at)?;
        }
        self.write(b")")?;
        if integer && (m == b"to_le_bytes" || m == b"to_be_bytes" || m == b"to_ne_bytes") {
            let x = self.text(b);
            let bytes: Option<&[u8]> = match x.get() {
                b"u8" | b"i8" => Some(b"(array u8 1)"),
                b"u16" | b"i16" => Some(b"(array u8 2)"),
                b"u32" | b"i32" => Some(b"(array u8 4)"),
                b"u64" | b"i64" => Some(b"(array u8 8)"),
                b"u128" | b"i128" => Some(b"(array u8 16)"),
                _ => None,
            };
            if let Some(arr) = bytes {
                return self.tys.intern(&mut self.system, arr);
            }
        }
        let result = std_result(m);
        match result {
            Std::Same => Ok(b),
            Std::Bool => Ok(self.tys.bool_),
            Std::Usize => Ok(self.tys.usize_),
            Std::U32 => self.tys.intern(&mut self.system, b"u32"),
            Std::OptionSame => self.tys.wrap(&mut self.system, b"option", b, b""),
            Std::Lease => {
                if h.get() == b"slice" || h.get() == b"slice-mut" || h.get() == b"array" {
                    let e = self.tys.element(&mut self.system, b, 1)?;
                    if self.text(e).get() == b"u8" {
                        self.tys.wrap(&mut self.system, b"option", e, b"")
                    } else {
                        let l = self.tys.wrap(&mut self.system, b"lease read", e, b"")?;
                        self.tys.wrap(&mut self.system, b"option", l, b"")
                    }
                } else {
                    Ok(UNKNOWN)
                }
            }
            Std::Element => {
                if h.get() == b"option" || h.get() == b"result" {
                    self.tys.element(&mut self.system, b, 1)
                } else {
                    Ok(UNKNOWN)
                }
            }
            Std::Unsigned => {
                let x = self.text(b);
                let mut u = [0u8; 8];
                let l = x.length;
                if l > 0 && l <= 8 {
                    u[..l].copy_from_slice(x.get());
                    u[0] = b'u';
                    return self.tys.intern(&mut self.system, &u[..l]);
                }
                Ok(UNKNOWN)
            }
            Std::Unknown => Ok(if want != UNKNOWN { want } else { UNKNOWN }),
        }
    }
}

pub(super) fn integer_form(m: &[u8], signed: bool) -> &'static [u8] {
    match m {
        b"wrapping_add" => b"add.wrap",
        b"wrapping_sub" => b"sub.wrap",
        b"wrapping_mul" => b"mul.wrap",
        b"saturating_add" => b"add.sat",
        b"saturating_sub" => b"sub.sat",
        b"saturating_mul" => b"mul.sat",
        b"wrapping_shl" => b"shl.mask",
        b"wrapping_shr" if signed => b"sar.mask",
        b"wrapping_shr" => b"shr.mask",
        _ => b"",
    }
}

pub(super) fn mutating_slice_method(m: &[u8]) -> bool {
    cap_common::text::words::one_of(
        m,
        &[
            b"copy_from_slice",
            b"copy_within",
            b"fill",
            b"reverse",
            b"rotate_left",
            b"rotate_right",
            b"swap",
            b"sort",
            b"sort_unstable",
            b"split_at_mut",
            b"get_mut",
            b"first_mut",
            b"last_mut",
            b"iter_mut",
            b"chunks_mut",
            b"chunks_exact_mut",
        ],
    )
}

fn std_result(m: &[u8]) -> Std {
    match m {
        b"wrapping_add"
        | b"wrapping_sub"
        | b"wrapping_mul"
        | b"wrapping_div"
        | b"wrapping_rem"
        | b"wrapping_neg"
        | b"wrapping_shl"
        | b"wrapping_shr"
        | b"saturating_add"
        | b"saturating_sub"
        | b"saturating_mul"
        | b"max"
        | b"min"
        | b"clamp"
        | b"abs"
        | b"pow"
        | b"rotate_left"
        | b"rotate_right"
        | b"swap_bytes"
        | b"to_ascii_lowercase"
        | b"to_ascii_uppercase"
        | b"div_ceil"
        | b"isolate_lowest_one"
        | b"trim"
        | b"trim_start"
        | b"trim_end"
        | b"clone" => Std::Same,
        b"is_ascii_alphabetic"
        | b"is_ascii_alphanumeric"
        | b"is_ascii_digit"
        | b"is_ascii_lowercase"
        | b"is_ascii_uppercase"
        | b"is_ascii_whitespace"
        | b"is_ascii_punctuation"
        | b"is_ascii_hexdigit"
        | b"is_power_of_two"
        | b"is_multiple_of"
        | b"is_some"
        | b"is_some_and"
        | b"is_none"
        | b"is_ok"
        | b"is_err"
        | b"is_empty"
        | b"starts_with"
        | b"ends_with"
        | b"contains" => Std::Bool,
        b"len" => Std::Usize,
        b"count_ones" | b"count_zeros" | b"leading_zeros" | b"trailing_zeros"
        | b"trailing_ones" | b"leading_ones" => Std::U32,
        b"checked_add" | b"checked_sub" | b"checked_mul" | b"checked_div" | b"checked_rem"
        | b"checked_shl" | b"checked_shr" | b"checked_neg" | b"strip_prefix" | b"strip_suffix" => {
            Std::OptionSame
        }
        b"unwrap_or" | b"unwrap" | b"expect" => Std::Element,
        b"unsigned_abs" => Std::Unsigned,
        b"first" | b"last" | b"get" => Std::Lease,
        _ => Std::Unknown,
    }
}
