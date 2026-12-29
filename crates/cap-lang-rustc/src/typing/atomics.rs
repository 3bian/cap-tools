// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::text::text_buf::TextBuf;

use crate::problem::Problem;
use crate::tys::{TYPE, Ty, UNKNOWN, put};

use super::calls::library_function;
use super::{NAME, Typing};

pub const ATOMICS: [(&[u8], &[u8]); 11] = [
    (b"AtomicBool", b"bool"),
    (b"AtomicU8", b"u8"),
    (b"AtomicI8", b"i8"),
    (b"AtomicU16", b"u16"),
    (b"AtomicI16", b"i16"),
    (b"AtomicU32", b"u32"),
    (b"AtomicI32", b"i32"),
    (b"AtomicU64", b"u64"),
    (b"AtomicI64", b"i64"),
    (b"AtomicUsize", b"usize"),
    (b"AtomicIsize", b"isize"),
];

const FETCHES: [(&[u8], &[u8]); 5] = [
    (b"fetch_add", b"add.wrap"),
    (b"fetch_sub", b"sub.wrap"),
    (b"fetch_and", b"and"),
    (b"fetch_or", b"or"),
    (b"fetch_xor", b"xor"),
];

pub const ORDERINGS: [(&[u8], &[u8]); 5] = [
    (b"Relaxed", b":relaxed"),
    (b"Release", b":release"),
    (b"Acquire", b":acquire"),
    (b"AcqRel", b":acq-rel"),
    (b"SeqCst", SEQ_CST),
];

pub const SEQ_CST: &[u8] = b":seq-cst";

impl Typing {
    pub(super) fn atomic_fence_call(
        &mut self,
        name: &[u8],
        first: u32,
    ) -> Result<Option<Ty>, Problem> {
        if first == NO_NODE || self.next(first)? != NO_NODE {
            return Ok(None);
        }
        let form: &[u8] = if self.names_atomic_item(name, b"fence")? {
            b"(atomic-fence "
        } else if self.names_atomic_item(name, b"compiler_fence")? {
            b"(compiler-fence "
        } else {
            return Ok(None);
        };
        let order = match self.ordering(first)? {
            Some(o) => o,
            None => return Ok(Some(self.tys.unit)),
        };
        self.write(form)?;
        self.write(order)?;
        self.write(b")")?;
        Ok(Some(self.tys.unit))
    }

    pub(super) fn atomic_method(
        &mut self,
        mark: u64,
        rt: Ty,
        m: &[u8],
        first: u32,
    ) -> Result<Option<Ty>, Problem> {
        if rt == UNKNOWN {
            return Ok(None);
        }
        let b = self.base(rt)?;
        if !self.tys.is(&mut self.system, b, b"atom") {
            return Ok(None);
        }
        let t = self.tys.element(&mut self.system, b, 1)?;
        if self.tys.is(&mut self.system, rt, b"lease") {
            self.out.insert(mark, b"(deref ")?;
            self.write(b")")?;
        }
        let mut args = [NO_NODE; 4];
        let mut n = 0;
        let mut at = first;
        while at != NO_NODE {
            if n < args.len() {
                args[n] = at;
            }
            n += 1;
            at = self.next(at)?;
        }
        let fetch = {
            let mut k = 0;
            while k < FETCHES.len() && FETCHES[k].0 != m {
                k += 1;
            }
            k
        };
        let weak = m == b"compare_exchange_weak";
        let rmw_op: &[u8] = if m == b"fetch_nand" {
            b":nand"
        } else if m == b"fetch_max" {
            if self.tys.integer(&mut self.system, t).1 {
                b":max"
            } else {
                b":umax"
            }
        } else if m == b"fetch_min" {
            if self.tys.integer(&mut self.system, t).1 {
                b":min"
            } else {
                b":umin"
            }
        } else {
            b""
        };
        if !rmw_op.is_empty() && n == 2 {
            let order = match self.ordering(args[1])? {
                Some(o) => o,
                None => return Ok(Some(UNKNOWN)),
            };
            let mut lead = [0u8; 48];
            let mut lw = TextBuf::new(&mut lead);
            put(&mut lw, b"(atomic-rmw ");
            put(&mut lw, rmw_op);
            put(&mut lw, b" ");
            let ll = lw.len();
            self.out.insert(mark, &lead[..ll])?;
            self.write(b" ")?;
            self.expression(args[0], t)?;
            self.write(b" {:order ")?;
            self.write(order)?;
            self.write(b"})")?;
            return Ok(Some(t));
        }
        let (head, values, orders): (&[u8], usize, usize) = match m {
            b"load" => (b"(deref ", 0, 1),
            b"store" => (b"(reset! ", 1, 1),
            b"swap" => (b"(reset-vals! ", 1, 1),
            b"compare_exchange" | b"compare_exchange_weak" => (b"(compare-and-set-vals! ", 2, 2),
            _ if fetch < FETCHES.len() => (b"(swap-vals! ", 1, 1),
            _ => (b"", 0, 0),
        };
        if head.is_empty() || n != values + orders {
            self.outside(&[
                b"the atomic method `",
                m,
                b"` (Cap's atom forms say `load`, `store`, `swap`, `compare_exchange`(`_weak`) and `fetch_add`/`sub`/`and`/`or`/`xor`/`nand`/`max`/`min`)",
            ]);
            return Ok(Some(UNKNOWN));
        }
        let order = match self.ordering(args[values])? {
            Some(o) => o,
            None => return Ok(Some(UNKNOWN)),
        };
        let failure = if orders == 2 {
            match self.ordering(args[values + 1])? {
                Some(o) => o,
                None => return Ok(Some(UNKNOWN)),
            }
        } else {
            b""
        };
        let mut meta = [0u8; 160];
        let mut w = TextBuf::new(&mut meta);
        let mut keys = [(b"".as_slice(), b"".as_slice()); 4];
        let mut kn = 0;
        if order != SEQ_CST {
            keys[kn] = (b":order ", order);
            kn += 1;
            keys[kn] = (b":rust/ordering ", order);
            kn += 1;
        }
        if !failure.is_empty() && failure != SEQ_CST {
            keys[kn] = (b":rust/failure ", failure);
            kn += 1;
        }
        if weak {
            keys[kn] = (b":rust/weak ", b"true");
            kn += 1;
        }
        let mut k = 0;
        while k < kn {
            put(&mut w, if k == 0 { b"^{" } else { b", " });
            put(&mut w, keys[k].0);
            put(&mut w, keys[k].1);
            k += 1;
        }
        if kn > 0 {
            put(&mut w, b"} ");
        }
        put(&mut w, head);
        let ml = w.len();
        let mut temp = [0u8; NAME];
        let tl = if values == 2 {
            self.fresh(b"c", &mut temp)
        } else {
            0
        };
        let mut lead = [0u8; NAME + 160];
        let mut lw = TextBuf::new(&mut lead);
        if fetch < FETCHES.len() {
            put(&mut lw, b"(field ");
        }
        if tl > 0 {
            put(&mut lw, b"(let [");
            put(&mut lw, &temp[..tl]);
            put(&mut lw, b" ");
        }
        put(&mut lw, &meta[..ml]);
        let ll = lw.len();
        self.out.insert(mark, &lead[..ll])?;
        if fetch < FETCHES.len() {
            self.write(b" ")?;
            self.write(FETCHES[fetch].1)?;
        }
        let mut k = 0;
        while k < values {
            self.write(b" ")?;
            self.expression(args[k], t)?;
            k += 1;
        }
        self.write(b")")?;
        if fetch < FETCHES.len() {
            self.write(b" 0)")?;
        }
        match m {
            b"load" | b"swap" => Ok(Some(t)),
            b"store" => Ok(Some(self.tys.unit)),
            _ if fetch < FETCHES.len() => Ok(Some(t)),
            _ => {
                let x = self.text(t);
                let mut r = [0u8; TYPE];
                let mut rw = TextBuf::new(&mut r);
                put(&mut rw, b"(result ");
                put(&mut rw, x.get());
                put(&mut rw, b" ");
                put(&mut rw, x.get());
                put(&mut rw, b")");
                let rl = rw.len();
                let c = &temp[..tl];
                self.write(b"] (if (field ")?;
                self.write(c)?;
                self.write(b" 0) (make ")?;
                self.write(&r[..rl])?;
                self.write(b" [:ok (field ")?;
                self.write(c)?;
                self.write(b" 1)]) (make ")?;
                self.write(&r[..rl])?;
                self.write(b" [:err (field ")?;
                self.write(c)?;
                self.write(b" 1)])))")?;
                Ok(Some(self.tys.intern(&mut self.system, &r[..rl])?))
            }
        }
    }

    pub(super) fn atomic_new(
        &mut self,
        name: &[u8],
        first: u32,
        want: Ty,
    ) -> Result<Option<Ty>, Problem> {
        if !name.ends_with(b".new") || first == NO_NODE || self.next(first)? != NO_NODE {
            return Ok(None);
        }
        let held = match self.atomic_type(&name[..name.len() - 4])? {
            Some(h) => h,
            None => return Ok(None),
        };
        let mut a = [0u8; 32];
        let mut w = TextBuf::new(&mut a);
        put(&mut w, b"(atom ");
        put(&mut w, held);
        put(&mut w, b")");
        let al = w.len();
        let atom = self.tys.intern(&mut self.system, &a[..al])?;
        let t = self.tys.intern(&mut self.system, held)?;
        if want != UNKNOWN && self.resolve(want)? != atom {
            self.outside(&[
                b"`",
                name,
                b"` other than as a `static`'s, a field's or a `let`'s value",
            ]);
            return Ok(Some(UNKNOWN));
        }
        self.expression(first, t)?;
        Ok(Some(atom))
    }

    pub(super) fn atomic_type(&mut self, name: &[u8]) -> Result<Option<&'static [u8]>, Problem> {
        let mut k = 0;
        while k < ATOMICS.len() {
            if self.names_atomic_item(name, ATOMICS[k].0)? {
                return Ok(Some(ATOMICS[k].1));
            }
            k += 1;
        }
        Ok(None)
    }

    fn imported_from_atomic(&mut self, name: &[u8], last: &[u8]) -> Result<bool, Problem> {
        if name.len() + 2 > NAME {
            return Ok(false);
        }
        let mut key = [0u8; NAME];
        key[..2].copy_from_slice(b"L/");
        key[2..2 + name.len()].copy_from_slice(name);
        let e = self.scope.item(&mut self.system, &key[..2 + name.len()])?;
        if e.ty == UNKNOWN {
            return Ok(false);
        }
        let m = self.text(e.ty);
        let m = m.get();
        let tail = if m.starts_with(b"core.") {
            &m[5..]
        } else if m.starts_with(b"std.") {
            &m[4..]
        } else {
            return Ok(false);
        };
        Ok(if last == b"atomic" {
            tail == b"sync.atomic"
        } else {
            tail == b"sync"
        })
    }

    fn names_atomic_item(&mut self, name: &[u8], item: &[u8]) -> Result<bool, Problem> {
        if !name.ends_with(item) {
            return Ok(false);
        }
        let rest = &name[..name.len() - item.len()];
        if rest.is_empty() {
            return Ok(!self.marked(b"d/", name)? && self.imported_from_atomic(name, b"atomic")?);
        }
        if library_function(name, b"sync.atomic", &[item]).is_some() {
            return Ok(true);
        }
        Ok(rest == b"atomic." && self.imported_from_atomic(b"atomic", b"sync")?)
    }

    fn ordering(&mut self, at: u32) -> Result<Option<&'static [u8]>, Problem> {
        if at != NO_NODE && self.node(at)?.kind == Kind::Symbol {
            let mut t = [0u8; NAME];
            let l = self.word(at, &mut t)?;
            let mut k = 0;
            while k < ORDERINGS.len() {
                let case = ORDERINGS[k].0;
                if l > case.len() + 1
                    && t[..l].ends_with(case)
                    && t[l - case.len() - 1] == b'.'
                    && self.names_atomic_item(&t[..l - case.len() - 1], b"Ordering")?
                {
                    return Ok(Some(ORDERINGS[k].1));
                }
                k += 1;
            }
        }
        self.outside(&[b"an atomic ordering not written as `Ordering::X` of `core::sync::atomic`"]);
        Ok(None)
    }
}
