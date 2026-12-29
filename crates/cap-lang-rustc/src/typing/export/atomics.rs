// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::export::place;
use cap_common::lisp::node::NO_NODE;

use crate::problem::Problem;
use crate::typing::atomics::{ATOMICS, ORDERINGS};
use crate::typing::{NAME, Typing, nodes_error};
use crate::tys::UNKNOWN;

const ATOMIC: &[u8] = b"core::sync::atomic::";

impl Typing {
    fn atom_method_rust(
        &mut self,
        meta: u32,
        form: u32,
        m: &[u8],
        from: u32,
    ) -> Result<(), Problem> {
        let place = self.child(form, 1)?;
        let mut ph = [0u8; NAME];
        let pl = self.head(place, &mut ph)?;
        if &ph[..pl] == b"deref" {
            let r = self.child(place, 1)?;
            self.expression_rust(r)?;
        } else {
            self.expression_rust(place)?;
        }
        self.write(b".")?;
        self.write(m)?;
        self.write(b"(")?;
        let mut at = self.child(form, from)?;
        let mut opt_map = NO_NODE;
        while at != NO_NODE {
            let nxt = self.next(at)?;
            if nxt == NO_NODE && self.is_map(at)? {
                opt_map = at;
                break;
            }
            self.expression_rust(at)?;
            self.write(b", ")?;
            at = nxt;
        }
        if opt_map != NO_NODE {
            self.explicit_ordering_rust(meta, opt_map)?;
        } else {
            self.ordering_rust(meta, b":rust/ordering")?;
        }
        if m.starts_with(b"compare_exchange") {
            self.write(b", ")?;
            if opt_map != NO_NODE {
                let fail = self.map_value(opt_map, b":failure")?;
                if fail != NO_NODE {
                    self.ordering_keyword_rust(fail)?;
                } else {
                    self.explicit_ordering_rust(meta, opt_map)?;
                }
            } else {
                self.ordering_rust(meta, b":rust/failure")?;
            }
        }
        self.write(b")")
    }

    fn atom_place(&mut self, x: u32) -> Result<bool, Problem> {
        let mut t = [0u8; place::TYPE];
        let l = match place::type_of(&mut self.system, &mut self.nodes, &self.places, x, &mut t) {
            Ok(l) => l,
            Err(e) => return Err(nodes_error(e)),
        };
        let (a, b) = cap_common::text::datum::head(&t[..l]);
        Ok(&t[a..b] == b"atom")
    }

    fn atom_place_write(&mut self, place: u32) -> Result<(), Problem> {
        let mut ph = [0u8; NAME];
        let pl = self.head(place, &mut ph)?;
        if &ph[..pl] == b"deref" {
            let r = self.child(place, 1)?;
            self.expression_rust(r)
        } else {
            self.expression_rust(place)
        }
    }

    pub(super) fn atom_type_rust(&mut self, ty: u32) -> Result<(), Problem> {
        let held = self.child(ty, 1)?;
        let mut t = [0u8; NAME];
        let l = self.word(held, &mut t)?;
        self.atomic_name(&t[..l])
    }

    fn atomic_name(&mut self, held: &[u8]) -> Result<(), Problem> {
        let mut k = 0;
        while k < ATOMICS.len() {
            if ATOMICS[k].1 == held {
                self.write(ATOMIC)?;
                return self.write(ATOMICS[k].0);
            }
            k += 1;
        }
        self.write(b"/* atom */ ()")?;
        self.outside(&[
            b"an atom of `",
            held,
            b"` (`core::sync::atomic` holds integers and `bool`)",
        ]);
        Ok(())
    }

    fn atomic_new_rust(&mut self, held: &[u8], value: u32) -> Result<(), Problem> {
        self.atomic_name(held)?;
        self.write(b"::new(")?;
        self.expression_rust(value)?;
        self.write(b")")
    }

    pub(super) fn atomic_rust(&mut self, index: u32) -> Result<bool, Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(index, &mut h)?;
        let (meta, form) = if &h[..hl] == b"meta" {
            let map = self.child(index, 1)?;
            (index, self.next(map)?)
        } else {
            (NO_NODE, index)
        };
        let hl = self.head(form, &mut h)?;
        match &h[..hl] {
            b"atomic-load" => {
                let place = self.child(form, 1)?;
                let opt = self.next(place)?;
                self.atom_place_write(place)?;
                self.write(b".load(")?;
                self.explicit_ordering_rust(meta, opt)?;
                self.write(b")")?;
                return Ok(true);
            }
            b"atomic-store" => {
                let place = self.child(form, 1)?;
                let val = self.next(place)?;
                let opt = self.next(val)?;
                self.atom_place_write(place)?;
                self.write(b".store(")?;
                self.expression_rust(val)?;
                self.write(b", ")?;
                self.explicit_ordering_rust(meta, opt)?;
                self.write(b")")?;
                return Ok(true);
            }
            b"atomic-rmw" => {
                let op = self.child(form, 1)?;
                let place = self.next(op)?;
                let val = self.next(place)?;
                let opt = self.next(val)?;
                let mut o = [0u8; NAME];
                let ol = self.word(op, &mut o)?;
                let m: &[u8] = match &o[..ol] {
                    b":add" | b"add.wrap" => b"fetch_add",
                    b":sub" | b"sub.wrap" => b"fetch_sub",
                    b":and" | b"and" => b"fetch_and",
                    b":nand" => b"fetch_nand",
                    b":or" | b"or" => b"fetch_or",
                    b":xor" | b"xor" => b"fetch_xor",
                    b":max" | b":umax" => b"fetch_max",
                    b":min" | b":umin" => b"fetch_min",
                    _ => b"fetch_add",
                };
                self.atom_place_write(place)?;
                self.write(b".")?;
                self.write(m)?;
                self.write(b"(")?;
                self.expression_rust(val)?;
                self.write(b", ")?;
                self.explicit_ordering_rust(meta, opt)?;
                self.write(b")")?;
                return Ok(true);
            }
            b"atomic-fence" | b"compiler-fence" => {
                let arg = self.child(form, 1)?;
                self.write(ATOMIC)?;
                self.write(if &h[..hl] == b"atomic-fence" {
                    b"fence("
                } else {
                    b"compiler_fence("
                })?;
                if arg != NO_NODE && !self.is_map(arg)? {
                    self.ordering_keyword_rust(arg)?;
                } else {
                    self.explicit_ordering_rust(meta, arg)?;
                }
                self.write(b")")?;
                return Ok(true);
            }
            b"atomic-is-lock-free?" => {
                self.write(b"true")?;
                return Ok(true);
            }
            _ => {}
        }
        let m: &[u8] = match &h[..hl] {
            b"deref" => {
                let place = self.child(form, 1)?;
                if meta == NO_NODE && !self.atom_place(place)? {
                    return Ok(false);
                }
                b"load"
            }
            b"reset!" => b"store",
            b"reset-vals!" => b"swap",
            b"compare-and-set-vals!" => {
                if meta != NO_NODE && self.form_key(meta, b":rust/weak")? != NO_NODE {
                    b"compare_exchange_weak"
                } else {
                    b"compare_exchange"
                }
            }
            b"swap-vals!" => {
                self.outside(&[b"`swap-vals!` other than its old value, a `fetch_*`"]);
                return Ok(true);
            }
            _ => return Ok(false),
        };
        self.atom_method_rust(meta, form, m, 2)?;
        Ok(true)
    }

    pub(super) fn compare_exchange_rust(&mut self, value: u32) -> Result<(), Problem> {
        if !self.atomic_rust(value)? {
            self.outside(&[b"a compare-exchange `let` that is not one"]);
        }
        Ok(())
    }

    fn explicit_ordering_rust(&mut self, meta: u32, opt_map: u32) -> Result<(), Problem> {
        if opt_map != NO_NODE && self.is_map(opt_map)? {
            let ord = self.map_value(opt_map, b":order")?;
            if ord != NO_NODE {
                return self.ordering_keyword_rust(ord);
            }
        }
        if meta != NO_NODE {
            let ord = self.form_key(meta, b":order")?;
            if ord != NO_NODE {
                return self.ordering_keyword_rust(ord);
            }
        }
        self.ordering_rust(meta, b":rust/ordering")
    }

    pub(super) fn fetch_rust(&mut self, object: u32, slot: u32) -> Result<bool, Problem> {
        let mut z = [0u8; NAME];
        let zl = self.word(slot, &mut z)?;
        if &z[..zl] != b"0" {
            return Ok(false);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(object, &mut h)?;
        let (meta, form) = if &h[..hl] == b"meta" {
            let map = self.child(object, 1)?;
            (object, self.next(map)?)
        } else {
            (NO_NODE, object)
        };
        let hl = self.head(form, &mut h)?;
        if &h[..hl] != b"swap-vals!" {
            return Ok(false);
        }
        let op = self.child(form, 2)?;
        let mut o = [0u8; NAME];
        let ol = self.word(op, &mut o)?;
        let m: &[u8] = match &o[..ol] {
            b"add.wrap" => b"fetch_add",
            b"sub.wrap" => b"fetch_sub",
            b"and" => b"fetch_and",
            b"or" => b"fetch_or",
            b"xor" => b"fetch_xor",
            _ => {
                self.outside(&[
                    b"`swap-vals!` of `",
                    &o[..ol],
                    b"` (`core::sync::atomic` fetches add, sub, and, or and xor)",
                ]);
                return Ok(true);
            }
        };
        self.atom_method_rust(meta, form, m, 3)?;
        Ok(true)
    }

    pub(super) fn is_atom(&mut self, ty: u32) -> Result<bool, Problem> {
        if ty == NO_NODE {
            return Ok(false);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(ty, &mut h)?;
        Ok(&h[..hl] == b"atom")
    }

    fn ordering_keyword_rust(&mut self, node: u32) -> Result<(), Problem> {
        let mut t = [0u8; NAME];
        let l = self.word(node, &mut t)?;
        let case: &[u8] = match &t[..l] {
            b":relaxed" | b"relaxed" => b"Relaxed",
            b":acquire" | b"acquire" => b"Acquire",
            b":release" | b"release" => b"Release",
            b":acq-rel" | b"acq-rel" | b":acq_rel" => b"AcqRel",
            b":seq-cst" | b"seq-cst" | b":seq_cst" => b"SeqCst",
            _ => {
                let mut k = 0;
                let mut found: &[u8] = b"SeqCst";
                while k < ORDERINGS.len() {
                    if ORDERINGS[k].1 == &t[..l] {
                        found = ORDERINGS[k].0;
                        break;
                    }
                    k += 1;
                }
                found
            }
        };
        self.write(ATOMIC)?;
        self.write(b"Ordering::")?;
        self.write(case)
    }

    fn ordering_rust(&mut self, meta: u32, key: &[u8]) -> Result<(), Problem> {
        let v = if meta == NO_NODE {
            NO_NODE
        } else {
            self.form_key(meta, key)?
        };
        let mut case: &[u8] = b"SeqCst";
        if v != NO_NODE {
            let mut t = [0u8; NAME];
            let l = self.word(v, &mut t)?;
            let mut k = 0;
            while k < ORDERINGS.len() && ORDERINGS[k].1 != &t[..l] {
                k += 1;
            }
            if k == ORDERINGS.len() {
                self.outside(&[b"the atomic ordering `", &t[..l], b"`"]);
                return Ok(());
            }
            case = ORDERINGS[k].0;
        }
        self.write(ATOMIC)?;
        self.write(b"Ordering::")?;
        self.write(case)
    }

    pub(super) fn record_value(
        &mut self,
        record: &[u8],
        field: &[u8],
        value: u32,
    ) -> Result<(), Problem> {
        let t = match self.places.field(record, field) {
            Some(text) if !record.is_empty() => {
                let mut copy = [0u8; place::TYPE];
                copy[..text.len()].copy_from_slice(text);
                self.tys.intern(&mut self.system, &copy[..text.len()])?
            }
            _ => UNKNOWN,
        };
        if t != UNKNOWN && self.tys.is(&mut self.system, t, b"atom") {
            let held = self.tys.element(&mut self.system, t, 1)?;
            let held = self.text(held);
            return self.atomic_new_rust(held.get(), value);
        }
        self.expression_rust(value)
    }

    pub(super) fn value_of_type(&mut self, ty: u32, value: u32) -> Result<(), Problem> {
        if !self.is_atom(ty)? {
            return self.expression_rust(value);
        }
        let held = self.child(ty, 1)?;
        let mut t = [0u8; NAME];
        let l = self.word(held, &mut t)?;
        self.atomic_new_rust(&t[..l], value)
    }
}
