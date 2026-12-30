// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind as Atom;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_infer::text::Name;

use crate::typing::fault::Fault;
use crate::typing::source::{
    bytes, child, first, get, head, is_head, is_map, is_vector, next, symbol,
};
use crate::typing::types::{BOOL, F32, F64, F128, I32, Kind, LABEL, U16, U32, U64, USIZE, VOID};

use super::Typing;

impl Typing {
    pub fn asm(&mut self, system: &mut System, nodes: &mut Nodes, index: u32) -> Result<(), Fault> {
        let mut c = child(system, nodes, index, 1)?;
        let mut volatile = false;
        if is_map(system, nodes, c)? {
            let mut k = first(system, nodes, c)?;
            while k != NO_NODE {
                if let Some(s) = symbol(system, nodes, k)? {
                    if s.is(b":volatile") {
                        volatile = true;
                    } else if !s.is(b":goto") && !s.is(b":inline") {
                        return Err(self.uncovered(&[b"`asm` qualifier `", s.get(), b"`"]));
                    }
                }
                k = next(system, nodes, k)?;
                k = next(system, nodes, k)?;
            }
            c = next(system, nodes, c)?;
        }
        let text = c;
        let n = get(system, nodes, text)?;
        if n.kind != Atom::Text {
            return Err(self.uncovered(&[b"an `asm` template that is not a string"]));
        }
        let outs = next(system, nodes, text)?;
        let ins = next(system, nodes, outs)?;
        let clobbers = next(system, nodes, ins)?;
        let labels = next(system, nodes, clobbers)?;
        self.w(system, b"(asm {")?;
        let mut sep = false;
        if volatile {
            self.w(system, b":volatile true")?;
            sep = true;
        }
        if labels != NO_NODE && first(system, nodes, labels)? != NO_NODE {
            if sep {
                self.w(system, b", ")?;
            }
            self.w(system, b":goto [")?;
            let mut l = first(system, nodes, labels)?;
            let mut i = 0;
            while l != NO_NODE {
                if i > 0 {
                    self.w(system, b" ")?;
                }
                if let Some(s) = symbol(system, nodes, l)? {
                    let resolved = self.resolve_label(&s);
                    self.w(system, resolved.get())?;
                } else {
                    self.raw(system, nodes, l)?;
                }
                i += 1;
                l = next(system, nodes, l)?;
            }
            self.w(system, b"]")?;
        }
        self.w(system, b"} [")?;
        let mut count = 0;
        self.operands(system, nodes, outs, true, &mut count)?;
        let out_count = count;
        self.operands(system, nodes, ins, false, &mut count)?;
        if clobbers != NO_NODE {
            let mut k = first(system, nodes, clobbers)?;
            while k != NO_NODE {
                if count > 0 {
                    self.w(system, b", ")?;
                }
                self.w(system, b"(clobber ")?;
                self.raw(system, nodes, k)?;
                self.w(system, b")")?;
                count += 1;
                k = next(system, nodes, k)?;
            }
        }
        self.w(system, b"] ")?;
        let mut tbuf = [0u8; 8];
        let empty_template = match bytes(system, nodes, text, &mut tbuf) {
            Ok(Some(0)) => true,
            _ => false,
        };
        if empty_template {
            let mut synth = cap_infer::text::Text::new();
            let mut idx: u32 = 0;
            let mut list_i = 0u8;
            while list_i < 2 {
                let list = if list_i == 0 { outs } else { ins };
                let is_out = list_i == 0;
                if list != NO_NODE {
                    let mut o = first(system, nodes, list)?;
                    while o != NO_NODE {
                        let mut p = first(system, nodes, o)?;
                        if symbol(system, nodes, p)?.is_some() {
                            p = next(system, nodes, p)?;
                        }
                        let e = next(system, nodes, p)?;
                        if let Some(sym) = symbol(system, nodes, e)?
                            && let Some(l) = self.local(&sym)
                            && l.reg.length > 0
                        {
                            let mut cbuf = [0u8; 16];
                            let mut is_cap = false;
                            if let Ok(Some(cn)) = bytes(system, nodes, p, &mut cbuf) {
                                let mut ci = 0usize;
                                while ci < cn {
                                    if cbuf[ci] == b'C' {
                                        is_cap = true;
                                        break;
                                    }
                                    ci += 1;
                                }
                            }
                            if synth.length > 0 {
                                synth.put(b"\\n");
                            }
                            let cap_mv: &[u8] = if self.types.target.cheriot {
                                b"cmove "
                            } else {
                                b"ymv "
                            };
                            synth.put(if is_cap { cap_mv } else { b"mv " });
                            if is_out {
                                synth.put(b"%");
                                synth.number(idx as i64);
                                synth.put(b", ");
                                synth.put(l.reg.get());
                            } else {
                                synth.put(l.reg.get());
                                synth.put(b", %");
                                synth.number(idx as i64);
                            }
                        }
                        idx += 1;
                        o = next(system, nodes, o)?;
                    }
                }
                list_i += 1;
            }
            if synth.length > 0 {
                self.w(system, b"\"")?;
                self.w(system, synth.get())?;
                self.w(system, b"\"")?;
            } else {
                self.raw(system, nodes, text)?;
            }
        } else {
            let mut prefix = cap_infer::text::Text::new();
            if ins != NO_NODE {
                let mut o = first(system, nodes, ins)?;
                let mut in_idx = out_count;
                while o != NO_NODE {
                    let mut p = first(system, nodes, o)?;
                    if symbol(system, nodes, p)?.is_some() {
                        p = next(system, nodes, p)?;
                    }
                    let e = next(system, nodes, p)?;
                    if let Some(sym) = symbol(system, nodes, e)?
                        && let Some(l) = self.local(&sym)
                    {
                        if l.reg.length > 0 && l.entry_callee != u16::MAX {
                            let mut imp = cap_infer::text::Text::new();
                            if self.callee_import_symbol(l.entry_callee as usize, &mut imp) {
                                prefix.put(b"99:\\nauipcc ");
                                prefix.put(l.reg.get());
                                prefix.put(b", %%cheriot_compartment_hi(");
                                prefix.put(imp.get());
                                prefix.put(b")\\nclc ");
                                prefix.put(l.reg.get());
                                prefix.put(b", %%cheriot_compartment_lo_i(99b)(");
                                prefix.put(l.reg.get());
                                prefix.put(b")\\n");
                            }
                        } else if l.reg.length > 0 {
                            let mut cbuf = [0u8; 16];
                            let mut is_cap = false;
                            if let Ok(Some(cn)) = bytes(system, nodes, p, &mut cbuf) {
                                let mut ci = 0usize;
                                while ci < cn {
                                    if cbuf[ci] == b'C' {
                                        is_cap = true;
                                        break;
                                    }
                                    ci += 1;
                                }
                            }
                            let cap_mv: &[u8] = if self.types.target.cheriot {
                                b"cmove "
                            } else {
                                b"ymv "
                            };
                            prefix.put(if is_cap { cap_mv } else { b"mv " });
                            prefix.put(l.reg.get());
                            prefix.put(b", %");
                            prefix.number(in_idx as i64);
                            prefix.put(b"\\n");
                        }
                    }
                    in_idx += 1;
                    o = next(system, nodes, o)?;
                }
            }
            if self.local_label_count > 0 && labels != NO_NODE {
                let mut raw_buf = [0u8; 4096];
                let mut out_buf = [0u8; 4096];
                let node = get(system, nodes, text)?;
                let raw_n = (node.length as usize).min(raw_buf.len());
                let mut k = 0usize;
                while k < raw_n {
                    raw_buf[k] = match nodes.source_byte(system, node.start.offset + k as u64) {
                        Ok(b) => b,
                        Err(e) => return Err(crate::typing::source::lisp(e)),
                    };
                    k += 1;
                }
                let mut oi = 0usize;
                let mut ri = 0usize;
                let mut rewritten = false;
                while ri < raw_n && oi < out_buf.len() {
                    if ri + 3 < raw_n
                        && raw_buf[ri] == b'%'
                        && raw_buf[ri + 1] == b'l'
                        && raw_buf[ri + 2] == b'['
                    {
                        let mut end = ri + 3;
                        while end < raw_n && raw_buf[end] != b']' {
                            end += 1;
                        }
                        if end < raw_n
                            && let Some(nm) = cap_infer::text::Name::from(&raw_buf[ri + 3..end])
                        {
                            let resolved = self.resolve_label(&nm);
                            if resolved.get() != &raw_buf[ri + 3..end] {
                                let rb = resolved.get();
                                if oi + 3 + rb.len() < out_buf.len() {
                                    out_buf[oi] = b'%';
                                    out_buf[oi + 1] = b'l';
                                    out_buf[oi + 2] = b'[';
                                    oi += 3;
                                    out_buf[oi..oi + rb.len()].copy_from_slice(rb);
                                    oi += rb.len();
                                    out_buf[oi] = b']';
                                    oi += 1;
                                    ri = end + 1;
                                    rewritten = true;
                                    continue;
                                }
                            }
                        }
                    }
                    out_buf[oi] = raw_buf[ri];
                    oi += 1;
                    ri += 1;
                }
                if rewritten {
                    if prefix.length > 0 {
                        self.w(system, b"\"")?;
                        self.w(system, prefix.get())?;
                        self.w(system, &out_buf[1..oi])?;
                    } else {
                        self.w(system, &out_buf[..oi])?;
                    }
                } else if prefix.length > 0 {
                    self.w(system, b"\"")?;
                    self.w(system, prefix.get())?;
                    self.raw_from(system, nodes, text, 1)?;
                } else {
                    self.raw(system, nodes, text)?;
                }
            } else if prefix.length > 0 {
                self.w(system, b"\"")?;
                self.w(system, prefix.get())?;
                self.raw_from(system, nodes, text, 1)?;
            } else {
                self.raw(system, nodes, text)?;
            }
        }
        self.w(system, b")")
    }

    pub fn builtin(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        index: u32,
    ) -> Result<(), Fault> {
        let f = child(system, nodes, index, 1)?;
        let a = next(system, nodes, f)?;
        match name.get() {
            b"__builtin_operator_delete" => {
                let p_void = self.types.pointer(VOID)?;
                let ft = self.types.function(VOID, &[p_void], false)?;
                if let Some(sym) = Name::from(b"cxx/_ZdlPv") {
                    self.mention(system, &sym, ft)?;
                }
                self.w(system, b"(cxx/_ZdlPv ")?;
                self.value(system, nodes, a, p_void)?;
                self.w(system, b")")
            }
            b"__builtin_operator_new" => {
                let p_void = self.types.pointer(VOID)?;
                let ft = self.types.function(p_void, &[USIZE], false)?;
                let sym_b: &[u8] = if self.types.long(false) == U64 {
                    b"cxx/_Znwm"
                } else {
                    b"cxx/_Znwj"
                };
                if let Some(sym) = Name::from(sym_b) {
                    self.mention(system, &sym, ft)?;
                }
                self.w(system, b"(")?;
                self.w(system, sym_b)?;
                self.w(system, b" ")?;
                self.value(system, nodes, a, USIZE)?;
                self.w(system, b")")
            }
            b"__builtin_memcpy" => {
                let b = next(system, nodes, a)?;
                let c = next(system, nodes, b)?;
                let n = self.constant_value(system, nodes, c)?.unwrap_or(0) as u64;
                let p_void = self.types.pointer(VOID)?;
                let nd = self.tag(b"mc.d", b"");
                let ns = self.tag(b"mc.s", b"");
                self.w(system, b"(let [")?;
                self.w(system, nd.get())?;
                self.w(system, b" ")?;
                self.value(system, nodes, a, p_void)?;
                self.w(system, b", ")?;
                self.w(system, ns.get())?;
                self.w(system, b" ")?;
                self.value(system, nodes, b, p_void)?;
                self.w(system, b"] ")?;
                let mut i = 0u64;
                while i < n {
                    self.w(system, b"(set! (index ")?;
                    self.w(system, nd.get())?;
                    self.w(system, b" (the usize ")?;
                    self.number(system, i as i128)?;
                    self.w(system, b")) (index ")?;
                    self.w(system, ns.get())?;
                    self.w(system, b" (the usize ")?;
                    self.number(system, i as i128)?;
                    self.w(system, b"))) ")?;
                    i += 1;
                }
                self.w(system, nd.get())?;
                self.w(system, b")")
            }
            b"__builtin_memset" => {
                let b = next(system, nodes, a)?;
                let c = next(system, nodes, b)?;
                let n = self.constant_value(system, nodes, c)?.unwrap_or(0) as u64;
                let p_void = self.types.pointer(VOID)?;
                let nd = self.tag(b"ms.d", b"");
                let nv = self.tag(b"ms.v", b"");
                self.w(system, b"(let [")?;
                self.w(system, nd.get())?;
                self.w(system, b" ")?;
                self.value(system, nodes, a, p_void)?;
                self.w(system, b", ")?;
                self.w(system, nv.get())?;
                self.w(system, b" (cast u8 ")?;
                self.value(system, nodes, b, I32)?;
                self.w(system, b")] ")?;
                let mut i = 0u64;
                while i < n {
                    self.w(system, b"(set! (index ")?;
                    self.w(system, nd.get())?;
                    self.w(system, b" (the usize ")?;
                    self.number(system, i as i128)?;
                    self.w(system, b")) ")?;
                    self.w(system, nv.get())?;
                    self.w(system, b") ")?;
                    i += 1;
                }
                self.w(system, nd.get())?;
                self.w(system, b")")
            }
            b"__builtin_expect" => {
                let b = next(system, nodes, a)?;
                if !self.pure(system, nodes, b)? {
                    return Err(self.uncovered(&[
                        b"`__builtin_expect` with side effects in its second argument",
                    ]));
                }
                let t = self.types.long(true);
                self.value(system, nodes, a, t)
            }
            b"__builtin_object_size" | b"__builtin_dynamic_object_size" => {
                let b = next(system, nodes, a)?;
                let kind = if b != NO_NODE {
                    self.constant_value(system, nodes, b)?.unwrap_or(0)
                } else {
                    0
                };
                let val = if (kind & 2) != 0 {
                    0
                } else {
                    self.wrap(USIZE, -1)
                };
                self.literal(system, USIZE, val)
            }
            b"__builtin_constant_p" => {
                let v = if self.constant_value(system, nodes, a)?.is_some() {
                    1
                } else {
                    0
                };
                self.literal(system, I32, v)
            }
            b"__builtin_cheri_offset_get" => {
                if a == NO_NODE {
                    return Err(self
                        .uncovered(&[b"builtin `__builtin_cheri_offset_get` needs one argument"]));
                }
                let s = self.types.size_t();
                self.w(system, b"(let [cap.off ")?;
                self.emit(system, nodes, a)?;
                self.w(system, b"] (cast ")?;
                self.spell(system, s)?;
                self.w(
                    system,
                    b" (sub.wrap (cap-address cap.off) (cap-base cap.off))))",
                )
            }
            b"__builtin_cheri_offset_set" => {
                let b = next(system, nodes, a)?;
                if a == NO_NODE || b == NO_NODE {
                    return Err(self.uncovered(&[
                        b"builtin `__builtin_cheri_offset_set` needs two arguments",
                    ]));
                }
                let s = self.types.size_t();
                self.w(system, b"(let [cap.off ")?;
                self.emit(system, nodes, a)?;
                self.w(
                    system,
                    b"] (cap-with-address cap.off (add.wrap (cap-base cap.off) (cast ptraddr ",
                )?;
                self.value(system, nodes, b, s)?;
                self.w(system, b"))))")
            }
            n if crate::typing::builtins::capability(n).is_some() => {
                self.capability_builtin(system, nodes, n, a)
            }
            n if crate::typing::atomics::atomic(n).is_some() => {
                self.atomic_builtin(system, nodes, n, a)
            }
            n if bits(n).is_some() => self.bits_builtin(system, nodes, n, a),
            n if checked(n).is_some() => self.checked_builtin(system, nodes, n, a),
            b"__builtin_unreachable" => self.w(system, b"(unreachable)"),
            b"__builtin_trap" => self.w(system, b"(trap)"),
            b"__builtin_return_address" => self.w(system, b"(return-address)"),
            b"__builtin_frame_address" => self.w(system, b"(the (ptr u8) nil)"),
            b"__builtin_extract_return_addr" => {
                if a == NO_NODE {
                    return Err(
                        self.uncovered(&[b"`__builtin_extract_return_addr` without an argument"])
                    );
                }
                let t = self.type_of(system, nodes, a)?;
                let t = self.decay(t)?;
                self.value(system, nodes, a, t)
            }
            b"__builtin_strcmp" => {
                let v = self
                    .builtin_constant(system, nodes, name, index)?
                    .unwrap_or(0);
                self.literal(system, I32, v)
            }
            b"__builtin_strlen" => {
                let v = self
                    .builtin_constant(system, nodes, name, index)?
                    .unwrap_or(0);
                self.literal(system, USIZE, v)
            }
            b"__builtin_addressof" => {
                if a == NO_NODE {
                    return Err(self.uncovered(&[b"`__builtin_addressof` without an argument"]));
                }
                self.w(system, b"(addr-of ")?;
                self.emit(system, nodes, a)?;
                self.w(system, b")")
            }
            b"__builtin_launder" => {
                if a == NO_NODE {
                    return Err(self.uncovered(&[b"`__builtin_launder` without an argument"]));
                }
                self.emit(system, nodes, a)
            }
            b"__builtin_isnan" => {
                if a == NO_NODE {
                    return Err(self.uncovered(&[b"`__builtin_isnan` without an argument"]));
                }
                let ta = self.type_of(system, nodes, a)?;
                let tmp = self.tag(b"__cap_fp", b"");
                self.w(system, b"(let [")?;
                self.w(system, tmp.get())?;
                self.w(system, b" ")?;
                self.value(system, nodes, a, ta)?;
                self.w(system, b"] (cast i32 (ne ")?;
                self.w(system, tmp.get())?;
                self.w(system, b" ")?;
                self.w(system, tmp.get())?;
                self.w(system, b")))")
            }
            b"__builtin_isinf" => {
                if a == NO_NODE {
                    return Err(self.uncovered(&[b"`__builtin_isinf` without an argument"]));
                }
                let ta = self.type_of(system, nodes, a)?;
                let tmp = self.tag(b"__cap_fp", b"");
                let mut tspell = cap_infer::text::Text::new();
                self.types.spell(ta, &mut tspell);
                self.w(system, b"(let [")?;
                self.w(system, tmp.get())?;
                self.w(system, b" ")?;
                self.value(system, nodes, a, ta)?;
                self.w(system, b"] (cast i32 (if (eq ")?;
                self.w(system, tmp.get())?;
                self.w(system, b" ")?;
                self.w(system, tmp.get())?;
                self.w(system, b") (ne (fsub ")?;
                self.w(system, tmp.get())?;
                self.w(system, b" ")?;
                self.w(system, tmp.get())?;
                self.w(system, b") (cast ")?;
                self.w(system, tspell.get())?;
                self.w(system, b" (the i32 0))) false)))")
            }
            b"__builtin_isfinite" => {
                if a == NO_NODE {
                    return Err(self.uncovered(&[b"`__builtin_isfinite` without an argument"]));
                }
                let ta = self.type_of(system, nodes, a)?;
                let tmp = self.tag(b"__cap_fp", b"");
                let mut tspell = cap_infer::text::Text::new();
                self.types.spell(ta, &mut tspell);
                self.w(system, b"(let [")?;
                self.w(system, tmp.get())?;
                self.w(system, b" ")?;
                self.value(system, nodes, a, ta)?;
                self.w(system, b"] (cast i32 (eq (fsub ")?;
                self.w(system, tmp.get())?;
                self.w(system, b" ")?;
                self.w(system, tmp.get())?;
                self.w(system, b") (cast ")?;
                self.w(system, tspell.get())?;
                self.w(system, b" (the i32 0)))))")
            }
            b"__builtin_isinf_sign" => {
                if a == NO_NODE {
                    return Err(self.uncovered(&[b"`__builtin_isinf_sign` without an argument"]));
                }
                let ta = self.type_of(system, nodes, a)?;
                let tmp = self.tag(b"__cap_fp", b"");
                let mut tspell = cap_infer::text::Text::new();
                self.types.spell(ta, &mut tspell);
                self.w(system, b"(let [")?;
                self.w(system, tmp.get())?;
                self.w(system, b" ")?;
                self.value(system, nodes, a, ta)?;
                self.w(system, b"] (if (eq ")?;
                self.w(system, tmp.get())?;
                self.w(system, b" ")?;
                self.w(system, tmp.get())?;
                self.w(system, b") (if (ne (fsub ")?;
                self.w(system, tmp.get())?;
                self.w(system, b" ")?;
                self.w(system, tmp.get())?;
                self.w(system, b") (cast ")?;
                self.w(system, tspell.get())?;
                self.w(system, b" (the i32 0))) (if (lt ")?;
                self.w(system, tmp.get())?;
                self.w(system, b" (cast ")?;
                self.w(system, tspell.get())?;
                self.w(system, b" (the i32 0))) (the i32 -1) (the i32 1)) (the i32 0)) (the i32 0)))")
            }
            b"__builtin_huge_val" | b"__builtin_inf" => {
                self.w(system, b"(cast.bits f64 (the u64 0x7ff0000000000000))")
            }
            b"__builtin_huge_valf" | b"__builtin_inff" => {
                self.w(system, b"(cast.bits f32 (the u32 0x7f800000))")
            }
            b"__builtin_huge_vall" | b"__builtin_infl" => self.w(
                system,
                b"(cast.bits f128 (the u128 0x7fff0000000000000000000000000000))",
            ),
            b"__builtin_nan" | b"__builtin_nans" => {
                self.w(system, b"(cast.bits f64 (the u64 0x7ff8000000000000))")
            }
            b"__builtin_nanf" | b"__builtin_nansf" => {
                self.w(system, b"(cast.bits f32 (the u32 0x7fc00000))")
            }
            b"__builtin_nanl" | b"__builtin_nansl" => self.w(
                system,
                b"(cast.bits f128 (the u128 0x7fff8000000000000000000000000000))",
            ),
            b"__builtin_signbit" | b"__builtin_signbitf" | b"__builtin_signbitl" => {
                if a == NO_NODE {
                    return Err(self.uncovered(&[b"`", name.get(), b"` without an argument"]));
                }
                let ta = if name.is(b"__builtin_signbitf") {
                    F32
                } else if name.is(b"__builtin_signbitl") {
                    F128
                } else {
                    self.type_of(system, nodes, a)?
                };
                let sz = self.types.get(self.types.plain(ta)).size;
                if sz == 4 {
                    self.w(system, b"(cast i32 (shr.mask (cast.bits u32 ")?;
                    self.value(system, nodes, a, F32)?;
                    self.w(system, b") (the u32 31)))")
                } else if sz == 16 {
                    self.w(system, b"(cast i32 (shr.mask (cast.bits u128 ")?;
                    self.value(system, nodes, a, F128)?;
                    self.w(system, b") (the u128 127)))")
                } else {
                    self.w(system, b"(cast i32 (shr.mask (cast.bits u64 ")?;
                    self.value(system, nodes, a, F64)?;
                    self.w(system, b") (the u64 63)))")
                }
            }
            b"__builtin_copysign" | b"__builtin_copysignf" | b"__builtin_copysignl" => {
                let b = if a == NO_NODE {
                    NO_NODE
                } else {
                    next(system, nodes, a)?
                };
                if a == NO_NODE || b == NO_NODE {
                    return Err(self.uncovered(&[b"`", name.get(), b"` without two arguments"]));
                }
                if name.is(b"__builtin_copysignf") {
                    self.w(system, b"(cast.bits f32 (or (and (cast.bits u32 ")?;
                    self.value(system, nodes, a, F32)?;
                    self.w(system, b") (the u32 0x7fffffff)) (and (cast.bits u32 ")?;
                    self.value(system, nodes, b, F32)?;
                    self.w(system, b") (the u32 0x80000000))))")
                } else if name.is(b"__builtin_copysignl") {
                    self.w(system, b"(cast.bits f128 (or (and (cast.bits u128 ")?;
                    self.value(system, nodes, a, F128)?;
                    self.w(
                        system,
                        b") (the u128 0x7fffffffffffffffffffffffffffffff)) (and (cast.bits u128 ",
                    )?;
                    self.value(system, nodes, b, F128)?;
                    self.w(
                        system,
                        b") (the u128 0x80000000000000000000000000000000))))",
                    )
                } else {
                    self.w(system, b"(cast.bits f64 (or (and (cast.bits u64 ")?;
                    self.value(system, nodes, a, F64)?;
                    self.w(
                        system,
                        b") (the u64 0x7fffffffffffffff)) (and (cast.bits u64 ",
                    )?;
                    self.value(system, nodes, b, F64)?;
                    self.w(system, b") (the u64 0x8000000000000000))))")
                }
            }
            b"setjmp" | b"_setjmp" | b"sigsetjmp" | b"__sigsetjmp" | b"__builtin_setjmp" => {
                if a == NO_NODE {
                    return Err(self.uncovered(&[b"`setjmp` without an argument"]));
                }
                self.w(system, b"(cast i32 (setjmp ")?;
                self.emit(system, nodes, a)?;
                let b = next(system, nodes, a)?;
                if b != NO_NODE {
                    self.w(system, b" ")?;
                    self.value(system, nodes, b, I32)?;
                }
                self.w(system, b"))")
            }
            b"longjmp" | b"_longjmp" | b"siglongjmp" | b"__builtin_longjmp" => {
                let b = if a == NO_NODE {
                    NO_NODE
                } else {
                    next(system, nodes, a)?
                };
                if a == NO_NODE || b == NO_NODE {
                    return Err(self.uncovered(&[b"`longjmp` without two arguments"]));
                }
                self.w(system, b"(longjmp ")?;
                self.emit(system, nodes, a)?;
                self.w(system, b" ")?;
                self.value(system, nodes, b, I32)?;
                self.w(system, b")")
            }
            b"fegetround" => self.w(system, b"(cast i32 (fe-get-round))"),
            b"fesetround" => {
                if a == NO_NODE {
                    return Err(self.uncovered(&[b"`fesetround` without an argument"]));
                }
                self.w(system, b"(cast i32 (fe-set-round ")?;
                self.value(system, nodes, a, I32)?;
                self.w(system, b"))")
            }
            b"fetestexcept" => {
                if a == NO_NODE {
                    return Err(self.uncovered(&[b"`fetestexcept` without an argument"]));
                }
                self.w(system, b"(cast i32 (fe-test-except ")?;
                self.value(system, nodes, a, I32)?;
                self.w(system, b"))")
            }
            b"feclearexcept" => {
                if a == NO_NODE {
                    return Err(self.uncovered(&[b"`feclearexcept` without an argument"]));
                }
                self.w(system, b"(cast i32 (fe-clear-except ")?;
                self.value(system, nodes, a, I32)?;
                self.w(system, b"))")
            }
            b"__builtin_va_start" | b"va_start" => {
                if a == NO_NODE {
                    return Err(self.uncovered(&[b"`va_start` without an argument"]));
                }
                self.w(system, b"(va-start ")?;
                self.place(system, nodes, a)?;
                let b = next(system, nodes, a)?;
                if b != NO_NODE {
                    self.w(system, b" ")?;
                    self.emit(system, nodes, b)?;
                }
                self.w(system, b")")
            }
            b"__builtin_va_copy" | b"va_copy" => {
                let b = if a == NO_NODE {
                    NO_NODE
                } else {
                    next(system, nodes, a)?
                };
                if a == NO_NODE || b == NO_NODE {
                    return Err(self.uncovered(&[b"`va_copy` without two arguments"]));
                }
                self.w(system, b"(va-copy ")?;
                self.place(system, nodes, a)?;
                self.w(system, b" ")?;
                self.emit(system, nodes, b)?;
                self.w(system, b")")
            }
            b"__builtin_va_end" | b"va_end" => {
                if a == NO_NODE {
                    return Err(self.uncovered(&[b"`va_end` without an argument"]));
                }
                self.w(system, b"(va-end ")?;
                self.place(system, nodes, a)?;
                self.w(system, b")")
            }
            b"__builtin_complex" => {
                let b = if a == NO_NODE {
                    NO_NODE
                } else {
                    next(system, nodes, a)?
                };
                if a == NO_NODE || b == NO_NODE {
                    return Err(self.uncovered(&[b"`__builtin_complex` without two arguments"]));
                }
                let ta = self.type_of(system, nodes, a)?;
                let tb = self.type_of(system, nodes, b)?;
                let c = self.common(ta, tb);
                let base = if self.types.get(c).kind == Kind::Float {
                    c
                } else {
                    F64
                };
                self.w(system, b"(complex-make ")?;
                self.value(system, nodes, a, base)?;
                self.w(system, b" ")?;
                self.value(system, nodes, b, base)?;
                self.w(system, b")")
            }
            b"alloca" | b"__builtin_alloca" => {
                if a == NO_NODE {
                    return Err(self.uncovered(&[b"`alloca` without an argument"]));
                }
                self.w(system, b"(alloca (ptr u8) ")?;
                self.value(system, nodes, a, USIZE)?;
                self.w(system, b")")
            }
            b"__builtin_bswap16" => {
                let v = self.tag(b"__cap_bs", b"");
                self.w(system, b"(let [")?;
                self.w(system, v.get())?;
                self.w(system, b" ")?;
                self.value(system, nodes, a, U16)?;
                self.w(system, b"] (or (shl.mask ")?;
                self.w(system, v.get())?;
                self.w(system, b" (the u16 8)) (shr.trap ")?;
                self.w(system, v.get())?;
                self.w(system, b" (the u16 8))))")
            }
            b"__builtin_bswap32" => {
                let v = self.tag(b"__cap_bs", b"");
                self.w(system, b"(let [")?;
                self.w(system, v.get())?;
                self.w(system, b" ")?;
                self.value(system, nodes, a, U32)?;
                self.w(system, b"] (or (or (shl.mask ")?;
                self.w(system, v.get())?;
                self.w(system, b" (the u32 24)) (and (shl.mask ")?;
                self.w(system, v.get())?;
                self.w(
                    system,
                    b" (the u32 8)) (the u32 0x00ff0000))) (or (and (shr.trap ",
                )?;
                self.w(system, v.get())?;
                self.w(system, b" (the u32 8)) (the u32 0x0000ff00)) (shr.trap ")?;
                self.w(system, v.get())?;
                self.w(system, b" (the u32 24)))))")
            }
            b"__builtin_bswap64" => {
                let v = self.tag(b"__cap_bs", b"");
                self.w(system, b"(let [")?;
                self.w(system, v.get())?;
                self.w(system, b" ")?;
                self.value(system, nodes, a, U64)?;
                self.w(system, b"] (or (or (or (shl.mask ")?;
                self.w(system, v.get())?;
                self.w(system, b" (the u64 56)) (and (shl.mask ")?;
                self.w(system, v.get())?;
                self.w(
                    system,
                    b" (the u64 40)) (the u64 0x00ff000000000000))) (or (and (shl.mask ",
                )?;
                self.w(system, v.get())?;
                self.w(
                    system,
                    b" (the u64 24)) (the u64 0x0000ff0000000000)) (and (shl.mask ",
                )?;
                self.w(system, v.get())?;
                self.w(
                    system,
                    b" (the u64 8)) (the u64 0x000000ff00000000)))) (or (or (and (shr.trap ",
                )?;
                self.w(system, v.get())?;
                self.w(
                    system,
                    b" (the u64 8)) (the u64 0x00000000ff000000)) (and (shr.trap ",
                )?;
                self.w(system, v.get())?;
                self.w(
                    system,
                    b" (the u64 24)) (the u64 0x0000000000ff0000))) (or (and (shr.trap ",
                )?;
                self.w(system, v.get())?;
                self.w(
                    system,
                    b" (the u64 40)) (the u64 0x000000000000ff00)) (shr.trap ",
                )?;
                self.w(system, v.get())?;
                self.w(system, b" (the u64 56))))))")
            }
            b"__builtin_assume" => self.w(system, b"(begin)"),
            b"__builtin_no_change_bounds" => self.emit(system, nodes, a),
            b"__builtin_align_down" | b"__builtin_align_up" | b"__builtin_is_aligned" => {
                let b = next(system, nodes, a)?;
                let ta = self.type_of(system, nodes, a)?;
                let ta = self.decay(ta)?;
                let is_ptr = self.types.is_pointer(ta);
                let sz = USIZE;
                let vp = self.tag(b"__cap_ap", b"");
                let va = self.tag(b"__cap_aa", b"");
                let vm = self.tag(b"__cap_am", b"");
                self.w(system, b"(let [")?;
                self.w(system, vp.get())?;
                self.w(system, b" ")?;
                self.value(system, nodes, a, ta)?;
                self.w(system, b", ")?;
                self.w(system, va.get())?;
                self.w(system, b" ")?;
                self.value(system, nodes, b, sz)?;
                self.w(system, b", ")?;
                self.w(system, vm.get())?;
                self.w(system, b" (sub.wrap ")?;
                self.w(system, va.get())?;
                self.w(system, b" (the ")?;
                self.spell(system, sz)?;
                self.w(system, b" 1))] ")?;
                if name.get() == b"__builtin_is_aligned" {
                    self.w(system, b"(eq (and ")?;
                    if is_ptr {
                        self.w(system, b"(cast usize (cap-address ")?;
                        self.w(system, vp.get())?;
                        self.w(system, b"))")?;
                    } else {
                        self.w(system, b"(cast ")?;
                        self.spell(system, sz)?;
                        self.w(system, b" ")?;
                        self.w(system, vp.get())?;
                        self.w(system, b")")?;
                    }
                    self.w(system, b" ")?;
                    self.w(system, vm.get())?;
                    self.w(system, b") (the ")?;
                    self.spell(system, sz)?;
                    self.w(system, b" 0)))")
                } else {
                    let up = name.get() == b"__builtin_align_up";
                    if is_ptr {
                        self.w(system, b"(cap-with-address ")?;
                        self.w(system, vp.get())?;
                        self.w(system, b" (and ")?;
                        if up {
                            self.w(system, b"(add.wrap (cast usize (cap-address ")?;
                            self.w(system, vp.get())?;
                            self.w(system, b")) ")?;
                            self.w(system, vm.get())?;
                            self.w(system, b")")?;
                        } else {
                            self.w(system, b"(cast usize (cap-address ")?;
                            self.w(system, vp.get())?;
                            self.w(system, b"))")?;
                        }
                        self.w(system, b" (not ")?;
                        self.w(system, vm.get())?;
                        self.w(system, b"))))")
                    } else {
                        self.w(system, b"(cast ")?;
                        self.spell(system, ta)?;
                        self.w(system, b" (and ")?;
                        if up {
                            self.w(system, b"(add.wrap (cast ")?;
                            self.spell(system, sz)?;
                            self.w(system, b" ")?;
                            self.w(system, vp.get())?;
                            self.w(system, b") ")?;
                            self.w(system, vm.get())?;
                            self.w(system, b")")?;
                        } else {
                            self.w(system, b"(cast ")?;
                            self.spell(system, sz)?;
                            self.w(system, b" ")?;
                            self.w(system, vp.get())?;
                            self.w(system, b")")?;
                        }
                        self.w(system, b" (not ")?;
                        self.w(system, vm.get())?;
                        self.w(system, b"))))")
                    }
                }
            }
            b"__builtin_prefetch" => {
                self.w(system, b"(begin")?;
                let mut c = a;
                while c != NO_NODE {
                    self.w(system, b" ")?;
                    self.effect(system, nodes, c)?;
                    c = next(system, nodes, c)?;
                }
                self.w(system, b")")
            }
            _ => {
                let p = self.choose(system, nodes, a)?;
                self.emit(system, nodes, p)
            }
        }
    }

    pub fn builtin_constant(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        index: u32,
    ) -> Result<Option<i128>, Fault> {
        let f = child(system, nodes, index, 1)?;
        let a = next(system, nodes, f)?;
        match name.get() {
            b"__builtin_constant_p" => {
                Ok(Some(if self.constant_value(system, nodes, a)?.is_some() {
                    1
                } else {
                    0
                }))
            }
            b"__builtin_choose_expr" => {
                let p = self.choose(system, nodes, a)?;
                self.constant_value(system, nodes, p)
            }
            b"__builtin_expect" => self.constant_value(system, nodes, a),
            b"__builtin_object_size" | b"__builtin_dynamic_object_size" => {
                let b = next(system, nodes, a)?;
                let kind = if b != NO_NODE {
                    self.constant_value(system, nodes, b)?.unwrap_or(0)
                } else {
                    0
                };
                if (kind & 2) != 0 {
                    Ok(Some(0))
                } else {
                    Ok(Some(self.wrap(USIZE, -1)))
                }
            }
            b"__builtin_strlen" => {
                if a != NO_NODE && get(system, nodes, a)?.kind == Atom::Text {
                    let mut sa = [0u8; 1024];
                    match bytes(system, nodes, a, &mut sa)? {
                        Some(la) => {
                            let mut i = 0;
                            while i < la && sa[i] != 0 {
                                i += 1;
                            }
                            return Ok(Some(i as i128));
                        }
                        None => {
                            return Ok(Some(get(system, nodes, a)?.text_length as i128));
                        }
                    }
                }
                Ok(None)
            }
            b"__builtin_strcmp" => {
                let b = next(system, nodes, a)?;
                if a != NO_NODE
                    && b != NO_NODE
                    && get(system, nodes, a)?.kind == Atom::Text
                    && get(system, nodes, b)?.kind == Atom::Text
                {
                    let mut sa = [0u8; 256];
                    let mut sb = [0u8; 256];
                    let la = match bytes(system, nodes, a, &mut sa)? {
                        Some(n) => n,
                        None => return Ok(None),
                    };
                    let lb = match bytes(system, nodes, b, &mut sb)? {
                        Some(n) => n,
                        None => return Ok(None),
                    };
                    let mut i = 0;
                    let lim = if la < lb { la } else { lb };
                    let mut cmp: i128 = 0;
                    while i < lim {
                        if sa[i] != sb[i] {
                            cmp = if sa[i] < sb[i] { -1 } else { 1 };
                            break;
                        }
                        i += 1;
                    }
                    if cmp == 0 && la != lb {
                        cmp = if la < lb { -1 } else { 1 };
                    }
                    return Ok(Some(cmp));
                }
                Ok(None)
            }
            n if bits(n).is_some() => {
                let (op, sz) = match bits(n) {
                    Some(x) => x,
                    None => return Ok(None),
                };
                let v = match self.constant_value(system, nodes, a)? {
                    Some(v) => v,
                    None => return Ok(None),
                };
                let width: u32 = match sz {
                    0 => 32,
                    1 => (self.types.get(self.types.long(false)).size * 8) as u32,
                    2 => 64,
                    _ => {
                        let ta = self.type_of(system, nodes, a)?;
                        (self.types.get(ta).size * 8) as u32
                    }
                };
                let mask: u64 = if width >= 64 {
                    u64::MAX
                } else {
                    (1u64 << width) - 1
                };
                let u = (v as u64) & mask;
                let res: i128 = match op {
                    b'c' => {
                        if u == 0 {
                            width as i128
                        } else if width == 32 {
                            (u as u32).leading_zeros() as i128
                        } else {
                            u.leading_zeros() as i128
                        }
                    }
                    b't' => {
                        if u == 0 {
                            width as i128
                        } else if width == 32 {
                            (u as u32).trailing_zeros() as i128
                        } else {
                            u.trailing_zeros() as i128
                        }
                    }
                    b'p' => u.count_ones() as i128,
                    b'f' => {
                        if u == 0 {
                            0
                        } else {
                            u.trailing_zeros() as i128 + 1
                        }
                    }
                    _ => return Ok(None),
                };
                Ok(Some(res))
            }
            _ => Ok(None),
        }
    }

    pub fn builtin_name(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<Name>, Fault> {
        if !is_head(system, nodes, index, b"call")? {
            return Ok(None);
        }
        let f = child(system, nodes, index, 1)?;
        Ok(match symbol(system, nodes, f)? {
            Some(s) if s.is(b"__builtin_memcpy") || s.is(b"__builtin_memset") => {
                let a = next(system, nodes, f)?;
                let b = if a == NO_NODE {
                    NO_NODE
                } else {
                    next(system, nodes, a)?
                };
                let c = if b == NO_NODE {
                    NO_NODE
                } else {
                    next(system, nodes, b)?
                };
                if c != NO_NODE
                    && next(system, nodes, c)? == NO_NODE
                    && let Some(n) = self.constant_value(system, nodes, c)?
                    && (0..=16).contains(&n)
                {
                    Some(s)
                } else {
                    None
                }
            }
            Some(s) if s.is(b"__builtin_strlen") => {
                let a = next(system, nodes, f)?;
                if a != NO_NODE
                    && next(system, nodes, a)? == NO_NODE
                    && get(system, nodes, a)?.kind == Atom::Text
                {
                    Some(s)
                } else {
                    None
                }
            }
            Some(s) if s.is(b"__builtin_strcmp") => {
                let a = next(system, nodes, f)?;
                let b = if a == NO_NODE {
                    NO_NODE
                } else {
                    next(system, nodes, a)?
                };
                if a != NO_NODE
                    && b != NO_NODE
                    && next(system, nodes, b)? == NO_NODE
                    && get(system, nodes, a)?.kind == Atom::Text
                    && get(system, nodes, b)?.kind == Atom::Text
                {
                    Some(s)
                } else {
                    None
                }
            }
            Some(s) if special(s.get()) => {
                if library_special(s.get())
                    && (self.local(&s).is_some() || self.decls.marked(system, &s, false)?)
                {
                    None
                } else {
                    Some(s)
                }
            }
            _ => None,
        })
    }

    pub fn builtin_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        index: u32,
    ) -> Result<u32, Fault> {
        let f = child(system, nodes, index, 1)?;
        let a = next(system, nodes, f)?;
        match name.get() {
            b"__builtin_bswap16" => Ok(U16),
            b"__builtin_bswap32" => Ok(U32),
            b"__builtin_bswap64" => Ok(U64),
            b"__builtin_expect" => Ok(self.types.long(true)),
            b"__builtin_no_change_bounds"
            | b"__builtin_align_down"
            | b"__builtin_align_up"
            | b"__builtin_extract_return_addr"
            | b"__builtin_launder" => {
                let t = self.type_of(system, nodes, a)?;
                self.decay(t)
            }
            b"__builtin_strcmp" => Ok(I32),
            b"__builtin_strlen" => Ok(USIZE),
            b"__builtin_addressof" => {
                let t = self.type_of(system, nodes, a)?;
                self.types.pointer(t)
            }
            b"__builtin_operator_new" => self.types.pointer(VOID),
            b"__builtin_operator_delete" => Ok(VOID),
            b"__builtin_is_aligned" => Ok(BOOL),
            b"__builtin_object_size" | b"__builtin_dynamic_object_size" => Ok(USIZE),
            b"__builtin_constant_p"
            | b"__builtin_isnan"
            | b"__builtin_isinf"
            | b"__builtin_isfinite"
            | b"__builtin_isinf_sign"
            | b"__builtin_signbit"
            | b"__builtin_signbitf"
            | b"__builtin_signbitl" => Ok(I32),
            b"__builtin_huge_valf"
            | b"__builtin_inff"
            | b"__builtin_nanf"
            | b"__builtin_nansf"
            | b"__builtin_copysignf" => Ok(F32),
            b"__builtin_huge_val"
            | b"__builtin_inf"
            | b"__builtin_nan"
            | b"__builtin_nans"
            | b"__builtin_copysign" => Ok(F64),
            b"__builtin_huge_vall"
            | b"__builtin_infl"
            | b"__builtin_nanl"
            | b"__builtin_nansl"
            | b"__builtin_copysignl" => Ok(F128),
            b"setjmp" | b"_setjmp" | b"sigsetjmp" | b"__sigsetjmp" | b"__builtin_setjmp"
            | b"fegetround" | b"fesetround" | b"fetestexcept" | b"feclearexcept" => Ok(I32),
            b"longjmp"
            | b"_longjmp"
            | b"siglongjmp"
            | b"__builtin_longjmp"
            | b"__builtin_va_start"
            | b"va_start"
            | b"__builtin_va_copy"
            | b"va_copy"
            | b"__builtin_va_end"
            | b"va_end"
            | b"__builtin_assume"
            | b"__builtin_prefetch"
            | b"__builtin_unreachable"
            | b"__builtin_trap" => Ok(VOID),
            b"alloca"
            | b"__builtin_alloca"
            | b"__builtin_return_address"
            | b"__builtin_frame_address"
            | b"__builtin_memcpy"
            | b"__builtin_memset" => self.types.pointer(VOID),
            b"__builtin_complex" => {
                let b = next(system, nodes, a)?;
                let ta = self.type_of(system, nodes, a)?;
                let tb = self.type_of(system, nodes, b)?;
                let c = self.common(ta, tb);
                let base = if self.types.get(c).kind == Kind::Float {
                    c
                } else {
                    F64
                };
                self.types.complex(base)
            }
            n if bits(n).is_some() => Ok(I32),
            n if checked(n).is_some() => Ok(BOOL),
            b"__builtin_choose_expr" => {
                let p = self.choose(system, nodes, a)?;
                self.type_of(system, nodes, p)
            }
            b"__builtin_cheri_offset_get" => Ok(self.types.size_t()),
            b"__builtin_cheri_offset_set" => {
                let t = self.type_of(system, nodes, a)?;
                self.decay(t)
            }
            n => match crate::typing::builtins::capability(n) {
                Some(c) => match c.result {
                    b"same" | b"sealed" | b"unsealed" => {
                        let t = self.type_of(system, nodes, a)?;
                        self.decay(t)
                    }
                    b"bool" => Ok(BOOL),
                    b"bytes" => self.types.pointer(VOID),
                    _ => Ok(self.types.size_t()),
                },
                None => self.atomic_type(system, nodes, n, a),
            },
        }
    }

    pub fn compound(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        t: u32,
    ) -> Result<(), Fault> {
        let a = child(system, nodes, index, 1)?;
        let init = next(system, nodes, a)?;
        let k = self.types.get(t).kind;
        if k == Kind::Array || k == Kind::Record || k == Kind::Union {
            return self.initializer(system, nodes, init, t, false);
        }
        let v = if is_vector(system, nodes, init)? {
            first(system, nodes, init)?
        } else {
            init
        };
        if v == NO_NODE {
            return self.zero(system, t);
        }
        self.value(system, nodes, v, t)
    }

    pub fn compound_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Fault> {
        let a = child(system, nodes, index, 1)?;
        let init = next(system, nodes, a)?;
        let t = self.ctype(system, nodes, a)?;
        self.sized(system, nodes, t, init)
    }

    pub fn elvis(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        t: u32,
    ) -> Result<(), Fault> {
        let a = child(system, nodes, index, 1)?;
        let b = next(system, nodes, a)?;
        let k = self.types.get(t).kind;
        if !self.types.is_scalar(t) {
            return Err(self.uncovered(&[b"`?:` on a value that is not a scalar"]));
        }
        let name = self.tag(b"elvis", b"");
        self.w(system, b"(let [")?;
        self.w(system, name.get())?;
        self.w(system, b" ")?;
        self.value(system, nodes, a, t)?;
        self.w(system, b"] (if (ne ")?;
        self.w(system, name.get())?;
        self.w(system, b" ")?;
        if k == Kind::Pointer {
            self.null(system, t)?;
        } else {
            self.zero(system, t)?;
        }
        self.w(system, b") ")?;
        self.w(system, name.get())?;
        self.w(system, b" ")?;
        self.value(system, nodes, b, t)?;
        self.w(system, b"))")
    }

    pub fn go_indirect(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        e: u32,
    ) -> Result<(), Fault> {
        let t = self.type_of(system, nodes, e)?;
        if t != LABEL {
            return Err(self
                .uncovered(&[b"`goto *` of a value that is not a label address kept in a local"]));
        }
        self.w(system, b"(go-indirect ")?;
        self.emit(system, nodes, e)?;
        self.w(system, b")")
    }

    pub fn label_type(&mut self, ty: u32) -> Result<Option<u32>, Fault> {
        let e = self.types.get(ty);
        if e.kind == Kind::Pointer && self.types.get(e.inner).kind == Kind::Void {
            return Ok(Some(LABEL));
        }
        if e.kind == Kind::Array {
            let i = self.types.get(e.inner);
            if i.kind == Kind::Pointer && self.types.get(i.inner).kind == Kind::Void {
                return Ok(Some(self.types.array(LABEL, e.length)?));
            }
        }
        Ok(None)
    }

    pub fn labels_named(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        name: &Name,
    ) -> Result<u32, Fault> {
        if index == NO_NODE || head(system, nodes, index)?.is_none() {
            return Ok(0);
        }
        let a = child(system, nodes, index, 1)?;
        let mut n = 0;
        if is_head(system, nodes, index, b"label")?
            && let Some(s) = symbol(system, nodes, a)?
            && s == *name
        {
            n = 1;
        }
        let mut c = a;
        while c != NO_NODE {
            n += self.labels_named(system, nodes, c, name)?;
            c = next(system, nodes, c)?;
        }
        Ok(n)
    }

    pub fn labels_only(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        init: u32,
    ) -> Result<bool, Fault> {
        if init == NO_NODE {
            return Ok(false);
        }
        if is_head(system, nodes, init, b"label-address")? {
            return Ok(true);
        }
        if is_head(system, nodes, init, b"if")? {
            let a = child(system, nodes, init, 2)?;
            let b = next(system, nodes, a)?;
            return Ok(b != NO_NODE
                && self.labels_only(system, nodes, a)?
                && self.labels_only(system, nodes, b)?);
        }
        if !is_vector(system, nodes, init)? {
            return Ok(false);
        }
        let mut c = first(system, nodes, init)?;
        if c == NO_NODE {
            return Ok(false);
        }
        while c != NO_NODE {
            let v = if is_head(system, nodes, c, b"designate")? {
                child(system, nodes, c, 2)?
            } else {
                c
            };
            if v == NO_NODE || !is_head(system, nodes, v, b"label-address")? {
                return Ok(false);
            }
            c = next(system, nodes, c)?;
        }
        Ok(true)
    }

    pub fn local_label(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        let mut c = child(system, nodes, index, 1)?;
        while c != NO_NODE {
            if let Some(s) = symbol(system, nodes, c)? {
                let body = self.body;
                if self.labels_named(system, nodes, body, &s)? > 1 {
                    let orig = self.short(&s)?;
                    let renamed = self.tag(orig.get(), b"");
                    if self.local_label_count < self.local_labels.len() {
                        self.local_labels[self.local_label_count] = (orig, renamed);
                        self.local_label_count += 1;
                    } else {
                        return Err(self.uncovered(&[
                            b"more than 32 nested `__label__` renamings in one function",
                        ]));
                    }
                }
            }
            c = next(system, nodes, c)?;
        }
        self.w(system, b"(begin)")
    }

    pub fn select(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Fault> {
        let e = child(system, nodes, index, 1)?;
        let t = self.type_of(system, nodes, e)?;
        let t = self.decay(t)?;
        let expr_const: u8 = if let Some(s) = symbol(system, nodes, e)? {
            if let Some(l) = self.local(&s) {
                l.consts
            } else if let Some(d) = self.decls.find(system, &s)? {
                d.value as u8
            } else {
                0
            }
        } else if is_head(system, nodes, e, b"cast")? {
            let ct = child(system, nodes, e, 1)?;
            self.type_const_levels(system, nodes, ct)? as u8
        } else {
            0
        };
        let mut exact = NO_NODE;
        let mut chosen = NO_NODE;
        let mut chosen_const = 0u8;
        let mut default = NO_NODE;
        let mut c = next(system, nodes, e)?;
        while c != NO_NODE {
            let k = first(system, nodes, c)?;
            let v = next(system, nodes, k)?;
            if let Some(s) = symbol(system, nodes, k)?
                && s.is(b":default")
            {
                default = v;
            } else {
                let at = self.ctype(system, nodes, k)?;
                if self.same_generic_type(at, t) {
                    let ac = self.type_const_levels(system, nodes, k)? as u8;
                    if ac == expr_const {
                        if exact != NO_NODE {
                            return Err(self.uncovered(&[
                                b"`_Generic` telling apart C types that are one Cap type",
                            ]));
                        }
                        exact = v;
                    } else if chosen != NO_NODE && chosen_const == ac {
                        return Err(self.uncovered(&[
                            b"`_Generic` telling apart C types that are one Cap type",
                        ]));
                    } else if chosen == NO_NODE {
                        chosen = v;
                        chosen_const = ac;
                    }
                }
            }
            c = next(system, nodes, c)?;
        }
        let chosen = if exact != NO_NODE {
            exact
        } else if chosen != NO_NODE {
            chosen
        } else {
            default
        };
        if chosen == NO_NODE {
            return Err(self.uncovered(&[b"`_Generic` with no association for its operand's type"]));
        }
        Ok(chosen)
    }

    pub fn statement_expression(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        t: u32,
    ) -> Result<(), Fault> {
        let a = child(system, nodes, index, 1)?;
        let last = self.last_item(system, nodes, a)?;
        if self.is_this_ip_expr(system, nodes, a, last)? {
            let ip = self.tag(b"this.ip", b"");
            self.w(system, b"(let [^:mut ")?;
            self.w(system, ip.get())?;
            self.w(
                system,
                b" (the usize 0)] (asm {:volatile true} [(out \"=r\" ",
            )?;
            self.w(system, ip.get())?;
            self.w(system, b")] \"auipc %0, 0\") ")?;
            if t == VOID {
                return self.w(system, b"(begin))");
            }
            self.w(system, b"(cast ")?;
            self.spell(system, t)?;
            self.w(system, b" ")?;
            self.w(system, ip.get())?;
            return self.w(system, b"))");
        }
        if self.has_label(system, nodes, index)? {
            return self.labeled_statement_expression(system, nodes, index, a, last, t);
        }
        let flat = self.flat;
        self.flat = false;
        let saved = self.local_count;
        let saved_labels = self.local_label_count;
        let r = self.statement_items(system, nodes, a, last, t);
        self.local_count = saved;
        self.local_label_count = saved_labels;
        self.flat = flat;
        r
    }

    pub fn statement_expression_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Fault> {
        let a = child(system, nodes, index, 1)?;
        let last = self.last_item(system, nodes, a)?;
        let saved = self.local_count;
        let mut c = a;
        let mut r = Ok(VOID);
        while c != NO_NODE {
            if is_head(system, nodes, c, b"local")? {
                match self.local_type(system, nodes, c) {
                    Ok((l, _, _)) => {
                        if let Err(e) = self.bind(l) {
                            r = Err(e);
                            break;
                        }
                    }
                    Err(e) => {
                        r = Err(e);
                        break;
                    }
                }
            }
            if c == last {
                let mut tail = c;
                while is_head(system, nodes, tail, b"label")? {
                    let lbl = child(system, nodes, tail, 1)?;
                    tail = next(system, nodes, lbl)?;
                }
                if tail != NO_NODE {
                    match self.is_statement(system, nodes, tail) {
                        Ok(false) => r = self.type_of(system, nodes, tail),
                        Ok(true) if is_head(system, nodes, tail, b"begin")? => {
                            r = self.statement_expression_type(system, nodes, tail);
                        }
                        Ok(true) => {}
                        Err(e) => r = Err(e),
                    }
                }
            }
            c = next(system, nodes, c)?;
        }
        self.local_count = saved;
        r
    }

    pub fn written(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        name: &Name,
    ) -> Result<bool, Fault> {
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => {
                let mut c = child(system, nodes, index, 0)?;
                while c != NO_NODE {
                    if self.written(system, nodes, c, name)? {
                        return Ok(true);
                    }
                    c = next(system, nodes, c)?;
                }
                return Ok(false);
            }
        };
        let a = child(system, nodes, index, 1)?;
        let mut target = match h.get() {
            b"set!" | b"pre-inc" | b"post-inc" | b"pre-dec" | b"post-dec" | b"addr-of"
            | b"borrow-mut" => a,
            b"set-op!" => next(system, nodes, a)?,
            _ => NO_NODE,
        };
        while target != NO_NODE
            && (is_head(system, nodes, target, b"index")?
                || is_head(system, nodes, target, b"field")?)
        {
            target = child(system, nodes, target, 1)?;
        }
        if target != NO_NODE
            && let Some(s) = symbol(system, nodes, target)?
            && s == *name
        {
            return Ok(true);
        }
        let mut c = a;
        while c != NO_NODE {
            if self.written(system, nodes, c, name)? {
                return Ok(true);
            }
            c = next(system, nodes, c)?;
        }
        Ok(false)
    }

    fn bits_builtin(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &[u8],
        argument: u32,
    ) -> Result<(), Fault> {
        let (op, size) = match bits(name) {
            Some(b) => b,
            None => return Err(self.uncovered(&[b"builtin `", name, b"`"])),
        };
        if argument == NO_NODE || next(system, nodes, argument)? != NO_NODE {
            return Err(self.uncovered(&[b"builtin `", name, b"` without one argument"]));
        }
        let ty = match size {
            0 => U32,
            1 => self.types.long(false),
            2 => U64,
            _ => {
                let t = self.type_of_node(system, nodes, argument)?;
                let e = self.types.get(t);
                if !self.types.is_integer(t) || e.signed || !(e.size == 4 || e.size == 8) {
                    return Err(self.uncovered(&[
                        b"builtin `",
                        name,
                        b"` of an operand that is not a 32- or 64-bit unsigned integer",
                    ]));
                }
                if e.size == 8 { U64 } else { U32 }
            }
        };
        let wide = ty == U64;
        let u: &[u8] = if wide { b"u64" } else { b"u32" };
        self.w(system, b"(begin (let [^:mut bits.t ")?;
        self.value(system, nodes, argument, ty)?;
        self.w(system, b"]")?;
        let mut t = [0u8; 128];
        if op == b'f' {
            let n = bits_lit(&mut t, u, b"0");
            self.w(system, b" (if (eq bits.t")?;
            self.w(system, &t[..n])?;
            self.w(system, b") (the i32 0) (begin")?;
        } else if op != b'p' {
            let n = bits_lit(&mut t, u, b"0");
            self.w(system, b" (if (eq bits.t")?;
            self.w(system, &t[..n])?;
            self.w(system, b") (trap))")?;
        }
        if op == b'c' {
            let shifts: &[&[u8]] = if wide {
                &[b"1", b"2", b"4", b"8", b"16", b"32"]
            } else {
                &[b"1", b"2", b"4", b"8", b"16"]
            };
            let mut si = 0;
            while si < shifts.len() {
                let n = bits_lit(&mut t, u, shifts[si]);
                self.w(system, b" (set! bits.t (or bits.t (shr.trap bits.t")?;
                self.w(system, &t[..n])?;
                self.w(system, b")))")?;
                si += 1;
            }
            self.w(system, b" (set! bits.t (not bits.t))")?;
        } else if op == b't' || op == b'f' {
            let zero = bits_lit(&mut t, u, b"0");
            let mut one = [0u8; 128];
            let o = bits_lit(&mut one, u, b"1");
            self.w(system, b" (set! bits.t (sub.wrap (and bits.t (sub.wrap")?;
            self.w(system, &t[..zero])?;
            self.w(system, b" bits.t))")?;
            self.w(system, &one[..o])?;
            self.w(system, b"))")?;
        }
        let [m1, m2, m4, h, top]: [&[u8]; 5] = if wide {
            [
                b"6148914691236517205",
                b"3689348814741910323",
                b"1085102592571150095",
                b"72340172838076673",
                b"56",
            ]
        } else {
            [
                b"1431655765",
                b"858993459",
                b"252645135",
                b"16843009",
                b"24",
            ]
        };
        let mut a = [0u8; 128];
        let mut b = [0u8; 128];
        let n1 = bits_lit(&mut a, u, b"1");
        let nm = bits_lit(&mut b, u, m1);
        self.w(
            system,
            b" (set! bits.t (sub.wrap bits.t (and (shr.trap bits.t",
        )?;
        self.w(system, &a[..n1])?;
        self.w(system, b")")?;
        self.w(system, &b[..nm])?;
        self.w(system, b")))")?;
        let n2 = bits_lit(&mut a, u, b"2");
        let nm = bits_lit(&mut b, u, m2);
        self.w(system, b" (set! bits.t (add.wrap (and bits.t")?;
        self.w(system, &b[..nm])?;
        self.w(system, b") (and (shr.trap bits.t")?;
        self.w(system, &a[..n2])?;
        self.w(system, b")")?;
        self.w(system, &b[..nm])?;
        self.w(system, b")))")?;
        let n4 = bits_lit(&mut a, u, b"4");
        let nm = bits_lit(&mut b, u, m4);
        self.w(
            system,
            b" (set! bits.t (and (add.wrap bits.t (shr.trap bits.t",
        )?;
        self.w(system, &a[..n4])?;
        self.w(system, b"))")?;
        self.w(system, &b[..nm])?;
        self.w(system, b"))")?;
        let nh = bits_lit(&mut a, u, h);
        let nt = bits_lit(&mut b, u, top);
        if op == b'f' {
            self.w(system, b" (add.wrap (cast i32 (shr.trap (mul.wrap bits.t")?;
            self.w(system, &a[..nh])?;
            self.w(system, b")")?;
            self.w(system, &b[..nt])?;
            self.w(system, b")) (the i32 1))))))")
        } else {
            self.w(system, b" (cast i32 (shr.trap (mul.wrap bits.t")?;
            self.w(system, &a[..nh])?;
            self.w(system, b")")?;
            self.w(system, &b[..nt])?;
            self.w(system, b"))))")
        }
    }

    fn capability_builtin(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &[u8],
        first_argument: u32,
    ) -> Result<(), Fault> {
        let c = match crate::typing::builtins::capability(name) {
            Some(c) => c,
            None => return Err(self.uncovered(&[b"builtin `", name, b"`"])),
        };
        let mut arguments = [NO_NODE; 4];
        let mut count = 0;
        let mut at = first_argument;
        while at != NO_NODE {
            if count == 4 {
                return Err(self.uncovered(&[
                    b"builtin `",
                    name,
                    b"` with more than four arguments",
                ]));
            }
            arguments[count] = at;
            count += 1;
            at = next(system, nodes, at)?;
        }
        if (name == b"__builtin_cheri_address_get" || name == b"__builtin_address_get")
            && count == 1
        {
            let at = self.type_of(system, nodes, arguments[0])?;
            let at = self.decay(at)?;
            let ae = self.types.get(at);
            let is_cap = ae.kind == Kind::Pointer || (ae.kind == Kind::Int && ae.intcap);
            if !is_cap {
                let s = self.types.size_t();
                self.w(system, b"(cast ")?;
                self.spell(system, s)?;
                self.w(system, b" ")?;
                self.emit(system, nodes, arguments[0])?;
                return self.w(system, b")");
            }
        }
        let wrap_size = c.result == b"ptraddr" || c.result == b"usize";
        let wrap_sealed = (c.result == b"sealed" || c.result == b"unsealed") && count > 0;
        if wrap_size {
            let s = self.types.size_t();
            self.w(system, b"(cast ")?;
            self.spell(system, s)?;
            self.w(system, b" ")?;
        } else if wrap_sealed {
            let pt = self.type_of(system, nodes, arguments[0])?;
            let pt = self.decay(pt)?;
            self.w(system, b"(cast ")?;
            self.spell(system, pt)?;
            self.w(system, b" ")?;
        }
        let t = c.template;
        let mut i = 0;
        while i < t.len() {
            if t[i] == b'%' && i + 1 < t.len() && t[i + 1] >= b'1' && t[i + 1] <= b'4' {
                let n = (t[i + 1] - b'1') as usize;
                if n >= count {
                    return Err(self.uncovered(&[b"builtin `", name, b"` with too few arguments"]));
                }
                let opk = crate::typing::builtins::operand(&c, n);
                if opk == b"int" {
                    let s = self.types.size_t();
                    self.value(system, nodes, arguments[n], s)?;
                } else if opk == b"sealed" {
                    self.w(system, b"(cast (sealed u8) ")?;
                    self.emit(system, nodes, arguments[n])?;
                    self.w(system, b")")?;
                } else if opk == b"cap" {
                    let at = self.type_of(system, nodes, arguments[n])?;
                    let at = self.decay(at)?;
                    let ae = self.types.get(at);
                    let is_cap = ae.kind == Kind::Pointer || (ae.kind == Kind::Int && ae.intcap);
                    if !is_cap {
                        self.w(system, b"(cast (ptr u8) ")?;
                        self.emit(system, nodes, arguments[n])?;
                        self.w(system, b")")?;
                    } else {
                        self.emit(system, nodes, arguments[n])?;
                    }
                } else {
                    self.emit(system, nodes, arguments[n])?;
                }
                i += 2;
            } else {
                self.w(system, &t[i..i + 1])?;
                i += 1;
            }
        }
        if wrap_size || wrap_sealed {
            self.w(system, b")")?;
        }
        Ok(())
    }

    fn checked_builtin(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &[u8],
        first_argument: u32,
    ) -> Result<(), Fault> {
        let (op, size, signed) = match checked(name) {
            Some(c) => c,
            None => return Err(self.uncovered(&[b"builtin `", name, b"`"])),
        };
        let a = first_argument;
        let b = if a == NO_NODE {
            NO_NODE
        } else {
            next(system, nodes, a)?
        };
        let r = if b == NO_NODE {
            NO_NODE
        } else {
            next(system, nodes, b)?
        };
        if r == NO_NODE || next(system, nodes, r)? != NO_NODE {
            return Err(self.uncovered(&[b"builtin `", name, b"` without three arguments"]));
        }
        let typed = match size {
            0 => None,
            1 => Some(if signed { I32 } else { U32 }),
            2 => Some(self.types.long(signed)),
            _ => Some(crate::typing::types::Types::integer(8, signed)),
        };
        let ta = match typed {
            Some(t) => t,
            None => self.type_of(system, nodes, a)?,
        };
        let tb = match typed {
            Some(t) => t,
            None => self.type_of(system, nodes, b)?,
        };
        let tp = self.type_of(system, nodes, r)?;
        let tp = self.types.plain(tp);
        let pe = self.types.get(tp);
        let tr = if pe.kind == Kind::Pointer {
            pe.inner
        } else {
            NO_NODE
        };
        let (ia, ib, ir) = (
            checked_integer(self, ta),
            checked_integer(self, tb),
            if tr == NO_NODE {
                None
            } else {
                checked_integer(self, tr)
            },
        );
        let ((as_, sa), (bs, sb), (rs, rsigned)) = match (ia, ib, ir) {
            (Some(x), Some(y), Some(z)) => (x, y, z),
            _ => {
                return Err(self.uncovered(&[
                    b"builtin `",
                    name,
                    b"` on operands or a result wider than 64 bits",
                ]));
            }
        };
        if as_ > 4 || bs > 4 || rs > 4 {
            return self
                .checked_builtin_64(system, nodes, op, a, b, r, ta, tb, tr, sa, sb, rs, rsigned);
        }
        let wide = if op == b"mul" && !sa && !sb {
            U64
        } else {
            crate::typing::types::I64
        };
        let w: &[u8] = if wide == U64 { b"u64" } else { b"i64" };
        self.w(system, b"(begin (let [ovf.w (")?;
        self.w(system, op)?;
        self.w(system, b".trap (cast ")?;
        self.w(system, w)?;
        self.w(system, b" ")?;
        self.value(system, nodes, a, ta)?;
        self.w(system, b") (cast ")?;
        self.w(system, w)?;
        self.w(system, b" ")?;
        self.value(system, nodes, b, tb)?;
        if is_head(system, nodes, r, b"addr-of")? {
            self.w(system, b"))] (set! ")?;
            let x = child(system, nodes, r, 1)?;
            self.emit(system, nodes, x)?;
            self.w(system, b" (cast ")?;
        } else {
            self.w(system, b"))] (set! (deref ")?;
            self.emit(system, nodes, r)?;
            self.w(system, b") (cast ")?;
        }
        self.spell(system, tr)?;
        self.w(system, b" ovf.w)) ")?;
        let bits = rs * 8;
        let max: i128 = if rsigned {
            (1i128 << (bits - 1)) - 1
        } else {
            (1i128 << bits) - 1
        };
        let min: i128 = if rsigned { -(1i128 << (bits - 1)) } else { 0 };
        if wide == U64 {
            self.w(system, b"(gt ovf.w (the u64 ")?;
            self.number(system, max)?;
            self.w(system, b"))))")
        } else {
            self.w(system, b"(if (lt ovf.w (the i64 ")?;
            self.number(system, min)?;
            self.w(system, b")) true (gt ovf.w (the i64 ")?;
            self.number(system, max)?;
            self.w(system, b")))))")
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn checked_builtin_64(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        op: &[u8],
        a: u32,
        b: u32,
        r: u32,
        ta: u32,
        tb: u32,
        tr: u32,
        sa: bool,
        sb: bool,
        rs: u64,
        rsigned: bool,
    ) -> Result<(), Fault> {
        let na = self.tag(b"ovf.a", b"");
        let nb = self.tag(b"ovf.b", b"");
        let nr = self.tag(b"ovf.r", b"");
        let ta64: &[u8] = if sa { b"i64" } else { b"u64" };
        let tb64: &[u8] = if sb { b"i64" } else { b"u64" };
        if op == b"add" || op == b"sub" {
            let nh = self.tag(b"ovf.h", b"");
            self.w(system, b"(begin (let [")?;
            self.w(system, na.get())?;
            self.w(system, b" (cast ")?;
            self.w(system, ta64)?;
            self.w(system, b" ")?;
            self.value(system, nodes, a, ta)?;
            self.w(system, b"), ")?;
            self.w(system, nb.get())?;
            self.w(system, b" (cast ")?;
            self.w(system, tb64)?;
            self.w(system, b" ")?;
            self.value(system, nodes, b, tb)?;
            self.w(system, b"), ")?;
            self.w(system, nr.get())?;
            self.w(system, b" (")?;
            self.w(system, op)?;
            self.w(system, b".wrap (cast u64 ")?;
            self.w(system, na.get())?;
            self.w(system, b") (cast u64 ")?;
            self.w(system, nb.get())?;
            self.w(system, b")), ")?;
            self.w(system, nh.get())?;
            if op == b"add" {
                self.w(system, b" (add.wrap (add.wrap ")?;
            } else {
                self.w(system, b" (sub.wrap (sub.wrap ")?;
            }
            if sa {
                self.w(system, b"(if (lt ")?;
                self.w(system, na.get())?;
                self.w(system, b" (the i64 0)) (the i64 -1) (the i64 0)) ")?;
            } else {
                self.w(system, b"(the i64 0) ")?;
            }
            if sb {
                self.w(system, b"(if (lt ")?;
                self.w(system, nb.get())?;
                self.w(system, b" (the i64 0)) (the i64 -1) (the i64 0))")?;
            } else {
                self.w(system, b"(the i64 0)")?;
            }
            if op == b"add" {
                self.w(system, b") (if (lt ")?;
                self.w(system, nr.get())?;
                self.w(system, b" (cast u64 ")?;
                self.w(system, na.get())?;
                self.w(system, b")) (the i64 1) (the i64 0)))] ")?;
            } else {
                self.w(system, b") (if (lt (cast u64 ")?;
                self.w(system, na.get())?;
                self.w(system, b") (cast u64 ")?;
                self.w(system, nb.get())?;
                self.w(system, b")) (the i64 1) (the i64 0)))] ")?;
            }
            if is_head(system, nodes, r, b"addr-of")? {
                self.w(system, b"(set! ")?;
                let x = child(system, nodes, r, 1)?;
                self.emit(system, nodes, x)?;
                self.w(system, b" (cast ")?;
            } else {
                self.w(system, b"(set! (deref ")?;
                self.emit(system, nodes, r)?;
                self.w(system, b") (cast ")?;
            }
            self.spell(system, tr)?;
            self.w(system, b" ")?;
            self.w(system, nr.get())?;
            self.w(system, b")) ")?;
            let bits = rs * 8;
            if !rsigned {
                if rs == 8 {
                    self.w(system, b"(ne ")?;
                    self.w(system, nh.get())?;
                    self.w(system, b" (the i64 0))))")
                } else {
                    let max: i128 = (1i128 << bits) - 1;
                    self.w(system, b"(if (ne ")?;
                    self.w(system, nh.get())?;
                    self.w(system, b" (the i64 0)) true (gt ")?;
                    self.w(system, nr.get())?;
                    self.w(system, b" (the u64 ")?;
                    self.number(system, max)?;
                    self.w(system, b")))))")
                }
            } else if rs == 8 {
                self.w(system, b"(ne ")?;
                self.w(system, nh.get())?;
                self.w(system, b" (if (lt (cast i64 ")?;
                self.w(system, nr.get())?;
                self.w(system, b") (the i64 0)) (the i64 -1) (the i64 0)))))")
            } else {
                let max: i128 = (1i128 << (bits - 1)) - 1;
                let min: i128 = -(1i128 << (bits - 1));
                self.w(system, b"(if (ne ")?;
                self.w(system, nh.get())?;
                self.w(system, b" (if (lt (cast i64 ")?;
                self.w(system, nr.get())?;
                self.w(
                    system,
                    b") (the i64 0)) (the i64 -1) (the i64 0))) true (if (lt (cast i64 ",
                )?;
                self.w(system, nr.get())?;
                self.w(system, b") (the i64 ")?;
                self.number(system, min)?;
                self.w(system, b")) true (gt (cast i64 ")?;
                self.w(system, nr.get())?;
                self.w(system, b") (the i64 ")?;
                self.number(system, max)?;
                self.w(system, b"))))))")
            }
        } else {
            let nau = self.tag(b"ovf.au", b"");
            let nbu = self.tag(b"ovf.bu", b"");
            let nm = self.tag(b"ovf.m", b"");
            let nneg = self.tag(b"ovf.n", b"");
            self.w(system, b"(begin (let [")?;
            self.w(system, na.get())?;
            self.w(system, b" (cast ")?;
            self.w(system, ta64)?;
            self.w(system, b" ")?;
            self.value(system, nodes, a, ta)?;
            self.w(system, b"), ")?;
            self.w(system, nb.get())?;
            self.w(system, b" (cast ")?;
            self.w(system, tb64)?;
            self.w(system, b" ")?;
            self.value(system, nodes, b, tb)?;
            self.w(system, b"), ")?;
            self.w(system, nau.get())?;
            if sa {
                self.w(system, b" (if (lt ")?;
                self.w(system, na.get())?;
                self.w(system, b" (the i64 0)) (sub.wrap (the u64 0) (cast u64 ")?;
                self.w(system, na.get())?;
                self.w(system, b")) (cast u64 ")?;
                self.w(system, na.get())?;
                self.w(system, b")), ")?;
            } else {
                self.w(system, b" ")?;
                self.w(system, na.get())?;
                self.w(system, b", ")?;
            }
            self.w(system, nbu.get())?;
            if sb {
                self.w(system, b" (if (lt ")?;
                self.w(system, nb.get())?;
                self.w(system, b" (the i64 0)) (sub.wrap (the u64 0) (cast u64 ")?;
                self.w(system, nb.get())?;
                self.w(system, b")) (cast u64 ")?;
                self.w(system, nb.get())?;
                self.w(system, b")), ")?;
            } else {
                self.w(system, b" ")?;
                self.w(system, nb.get())?;
                self.w(system, b", ")?;
            }
            self.w(system, nm.get())?;
            self.w(system, b" (mul.wrap ")?;
            self.w(system, nau.get())?;
            self.w(system, b" ")?;
            self.w(system, nbu.get())?;
            self.w(system, b"), ")?;
            self.w(system, nneg.get())?;
            if !sa && !sb {
                self.w(system, b" false, ")?;
            } else if sa && !sb {
                self.w(system, b" (if (eq ")?;
                self.w(system, nm.get())?;
                self.w(system, b" (the u64 0)) false (lt ")?;
                self.w(system, na.get())?;
                self.w(system, b" (the i64 0))), ")?;
            } else if !sa && sb {
                self.w(system, b" (if (eq ")?;
                self.w(system, nm.get())?;
                self.w(system, b" (the u64 0)) false (lt ")?;
                self.w(system, nb.get())?;
                self.w(system, b" (the i64 0))), ")?;
            } else {
                self.w(system, b" (if (eq ")?;
                self.w(system, nm.get())?;
                self.w(system, b" (the u64 0)) false (ne (lt ")?;
                self.w(system, na.get())?;
                self.w(system, b" (the i64 0)) (lt ")?;
                self.w(system, nb.get())?;
                self.w(system, b" (the i64 0)))), ")?;
            }
            self.w(system, nr.get())?;
            self.w(system, b" (if ")?;
            self.w(system, nneg.get())?;
            self.w(system, b" (sub.wrap (the u64 0) ")?;
            self.w(system, nm.get())?;
            self.w(system, b") ")?;
            self.w(system, nm.get())?;
            self.w(system, b")] ")?;
            if is_head(system, nodes, r, b"addr-of")? {
                self.w(system, b"(set! ")?;
                let x = child(system, nodes, r, 1)?;
                self.emit(system, nodes, x)?;
                self.w(system, b" (cast ")?;
            } else {
                self.w(system, b"(set! (deref ")?;
                self.emit(system, nodes, r)?;
                self.w(system, b") (cast ")?;
            }
            self.spell(system, tr)?;
            self.w(system, b" ")?;
            self.w(system, nr.get())?;
            self.w(system, b")) ")?;
            self.w(system, b"(if (if (eq ")?;
            self.w(system, nau.get())?;
            self.w(system, b" (the u64 0)) false (ne (div.trap ")?;
            self.w(system, nm.get())?;
            self.w(system, b" ")?;
            self.w(system, nau.get())?;
            self.w(system, b") ")?;
            self.w(system, nbu.get())?;
            self.w(system, b")) true ")?;
            let bits = rs * 8;
            if !rsigned {
                if rs == 8 {
                    self.w(system, nneg.get())?;
                    self.w(system, b")))")
                } else {
                    let max: i128 = (1i128 << bits) - 1;
                    self.w(system, b"(if ")?;
                    self.w(system, nneg.get())?;
                    self.w(system, b" true (gt ")?;
                    self.w(system, nm.get())?;
                    self.w(system, b" (the u64 ")?;
                    self.number(system, max)?;
                    self.w(system, b"))))))")
                }
            } else {
                let max_u: i128 = (1i128 << (bits - 1)) - 1;
                let min_abs_u: i128 = 1i128 << (bits - 1);
                self.w(system, b"(if ")?;
                self.w(system, nneg.get())?;
                self.w(system, b" (gt ")?;
                self.w(system, nm.get())?;
                self.w(system, b" (the u64 ")?;
                self.number(system, min_abs_u)?;
                self.w(system, b")) (gt ")?;
                self.w(system, nm.get())?;
                self.w(system, b" (the u64 ")?;
                self.number(system, max_u)?;
                self.w(system, b"))))))")
            }
        }
    }

    fn choose(&mut self, system: &mut System, nodes: &mut Nodes, c: u32) -> Result<u32, Fault> {
        let a = next(system, nodes, c)?;
        let b = next(system, nodes, a)?;
        match self.constant_value(system, nodes, c)? {
            Some(0) => Ok(b),
            Some(_) => Ok(a),
            None => {
                Err(self.uncovered(&[b"`__builtin_choose_expr` whose condition is not constant"]))
            }
        }
    }

    fn is_this_ip_expr(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        a: u32,
        last: u32,
    ) -> Result<bool, Fault> {
        let mut lbl_name = Name::new();
        let mut c = a;
        while c != NO_NODE {
            if is_head(system, nodes, c, b"loc")? {
                c = next(system, nodes, c)?;
                continue;
            }
            if is_head(system, nodes, c, b"local-label")? {
                let ln = child(system, nodes, c, 1)?;
                if let Some(s) = symbol(system, nodes, ln)? {
                    lbl_name = s;
                }
                c = next(system, nodes, c)?;
                continue;
            }
            if c == last && is_head(system, nodes, c, b"label")? {
                let ln = child(system, nodes, c, 1)?;
                let mut arg = next(system, nodes, ln)?;
                let mut saw_cast = false;
                while arg != NO_NODE && is_head(system, nodes, arg, b"cast")? {
                    let ct = child(system, nodes, arg, 1)?;
                    arg = next(system, nodes, ct)?;
                    saw_cast = true;
                }
                if saw_cast
                    && let Some(s) = symbol(system, nodes, ln)?
                    && (lbl_name.is_empty() || s == lbl_name)
                    && arg != NO_NODE
                    && is_head(system, nodes, arg, b"label-address")?
                {
                    let target = child(system, nodes, arg, 1)?;
                    if let Some(ts) = symbol(system, nodes, target)?
                        && ts == s
                    {
                        return Ok(true);
                    }
                }
                return Ok(false);
            }
            return Ok(false);
        }
        Ok(false)
    }

    fn labeled_statement_expression(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        a: u32,
        last: u32,
        t: u32,
    ) -> Result<(), Fault> {
        let saved_flat = self.flat;
        let saved_fn_flat = self.function_flat;
        let saved_locals = self.local_count;
        let saved_labels = self.local_label_count;
        let saved_hcount = self.hoisted_count;
        let saved_hnext = self.hoisted_next;
        let res_var = if t != VOID {
            Some(self.tag(b"se", b""))
        } else {
            None
        };
        if let Some(rv) = res_var {
            self.w(system, b"(let [^:mut ")?;
            self.w(system, rv.get())?;
            self.w(system, b" (the ")?;
            self.spell(system, t)?;
            self.w(system, b" (uninit ")?;
            self.spell(system, t)?;
            self.w(system, b"))] ")?;
        }
        self.hoist_children(system, nodes, index)?;
        self.local_count = saved_locals;
        let new_hcount = self.hoisted_count;
        let has_hoisted = new_hcount > saved_hcount;
        if has_hoisted {
            self.w(system, b"(let [")?;
            let mut i = saved_hcount;
            while i < new_hcount {
                let h = self.hoisted[i];
                if i > saved_hcount {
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
            self.w(system, b"] ")?;
        }
        self.hoisted_next = saved_hcount;
        self.flat = true;
        self.function_flat = true;
        self.w(system, b"(tagbody\n")?;
        let mut c = a;
        let mut r = Ok(());
        while c != NO_NODE {
            if c == last
                && let Some(rv) = res_var
            {
                let mut tail = c;
                while is_head(system, nodes, tail, b"label")? {
                    let lbl = child(system, nodes, tail, 1)?;
                    if let Some(s) = symbol(system, nodes, lbl)? {
                        let resolved = self.resolve_label(&s);
                        if let Err(e) = self.w(system, resolved.get()) {
                            r = Err(e);
                            break;
                        }
                        if let Err(e) = self.w(system, b"\n") {
                            r = Err(e);
                            break;
                        }
                    }
                    tail = next(system, nodes, lbl)?;
                }
                if r.is_err() {
                    break;
                }
                if tail != NO_NODE
                    && (!self.is_statement(system, nodes, tail)?
                        || is_head(system, nodes, tail, b"begin")?)
                {
                    r = self.w(system, b"(set! ");
                    if r.is_ok() {
                        r = self.w(system, rv.get());
                    }
                    if r.is_ok() {
                        r = self.w(system, b" ");
                    }
                    if r.is_ok() {
                        r = self.value(system, nodes, tail, t);
                    }
                    if r.is_ok() {
                        r = self.w(system, b")\n");
                    }
                } else if tail != NO_NODE {
                    r = self.flat_statement(system, nodes, tail);
                    if r.is_ok() {
                        r = self.w(system, b"\n");
                    }
                }
            } else {
                r = self.flat_statement(system, nodes, c);
                if r.is_ok() {
                    r = self.w(system, b"\n");
                }
            }
            if r.is_err() {
                break;
            }
            c = next(system, nodes, c)?;
        }
        if r.is_ok() {
            r = self.emit_cleanups(system, saved_locals);
        }
        if r.is_ok() {
            r = self.w(system, b")");
        }
        if r.is_ok() && has_hoisted {
            r = self.w(system, b")");
        }
        if r.is_ok()
            && let Some(rv) = res_var
        {
            r = self.w(system, b" ");
            if r.is_ok() {
                r = self.w(system, rv.get());
            }
            if r.is_ok() {
                r = self.w(system, b")");
            }
        }
        self.local_count = saved_locals;
        self.local_label_count = saved_labels;
        self.hoisted_count = saved_hcount;
        self.hoisted_next = saved_hnext;
        self.flat = saved_flat;
        self.function_flat = saved_fn_flat;
        r
    }

    fn last_item(&mut self, system: &mut System, nodes: &mut Nodes, a: u32) -> Result<u32, Fault> {
        let mut last = NO_NODE;
        let mut c = a;
        while c != NO_NODE {
            if !is_head(system, nodes, c, b"loc")? {
                last = c;
            }
            c = next(system, nodes, c)?;
        }
        Ok(last)
    }

    fn operands(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        list: u32,
        out: bool,
        count: &mut u32,
    ) -> Result<(), Fault> {
        if list == NO_NODE {
            return Ok(());
        }
        let mut o = first(system, nodes, list)?;
        while o != NO_NODE {
            if *count > 0 {
                self.w(system, b", ")?;
            }
            self.w(system, if out { b"(out " } else { b"(in " })?;
            let mut p = first(system, nodes, o)?;
            if symbol(system, nodes, p)?.is_some() {
                self.raw(system, nodes, p)?;
                self.w(system, b" ")?;
                p = next(system, nodes, p)?;
            }
            self.raw(system, nodes, p)?;
            self.w(system, b" ")?;
            let e = next(system, nodes, p)?;
            let mut c = [0u8; 16];
            let (immediate, symbolic) = match bytes(system, nodes, p, &mut c) {
                Ok(Some(n)) => (
                    crate::typing::gnu::immediate_constraint(&c[..n]),
                    n == 1 && c[0] == b'S',
                ),
                _ => (false, false),
            };
            if out {
                self.place(system, nodes, e)?;
            } else if immediate {
                if let Some(v) = self.constant_value(system, nodes, e)? {
                    let mut t = cap_infer::text::Text::new();
                    t.number(v as i64);
                    self.w(system, t.get())?;
                } else {
                    let ek = get(system, nodes, e)?.kind;
                    if ek == Atom::Text || ek == Atom::Bytes {
                        self.w(system, b"\"")?;
                        self.string(system, nodes, e)?;
                        self.w(system, b"\"")?;
                    } else if let Some(sym) = self.symbolic_address(system, nodes, e)? {
                        self.w(system, b"\"")?;
                        self.w(system, sym.get())?;
                        self.w(system, b"\"")?;
                    } else {
                        return Err(
                            self.uncovered(&[b"an asm \"i\" operand that is not a constant"])
                        );
                    }
                }
            } else if symbolic {
                match self.symbolic_address(system, nodes, e)? {
                    Some(sym) => {
                        self.w(system, b"\"")?;
                        self.w(system, sym.get())?;
                        self.w(system, b"\"")?;
                    }
                    None => {
                        return Err(self.uncovered(&[b"an asm \"S\" operand that is not a symbol"]));
                    }
                }
            } else {
                self.emit(system, nodes, e)?;
            }
            self.w(system, b")")?;
            *count += 1;
            o = next(system, nodes, o)?;
        }
        Ok(())
    }

    pub(crate) fn same_generic_type(&self, mut a: u32, mut b: u32) -> bool {
        let mut depth = 0;
        while depth < 16 {
            a = self.types.plain(a);
            b = self.types.plain(b);
            if a == b {
                return true;
            }
            let ea = self.types.get(a);
            let eb = self.types.get(b);
            if ea.kind == Kind::Pointer && eb.kind == Kind::Pointer {
                a = ea.inner;
                b = eb.inner;
                depth += 1;
                continue;
            }
            return false;
        }
        false
    }

    fn statement_items(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        a: u32,
        last: u32,
        t: u32,
    ) -> Result<(), Fault> {
        let saved_locals = self.local_count;
        self.w(system, b"(begin")?;
        let mut opened = 0;
        let mut c = a;
        let mut ran_cleanups = false;
        while c != NO_NODE {
            self.w(system, b"\n")?;
            if c == last
                && t != VOID
                && (!self.is_statement(system, nodes, c)? || is_head(system, nodes, c, b"begin")?)
            {
                if self.has_cleanups(saved_locals) {
                    let st = self.tag(b"se", b"");
                    self.w(system, b"(let [")?;
                    self.w(system, st.get())?;
                    self.w(system, b" ")?;
                    self.value(system, nodes, c, t)?;
                    self.w(system, b"]")?;
                    self.emit_cleanups(system, saved_locals)?;
                    self.w(system, b" ")?;
                    self.w(system, st.get())?;
                    self.w(system, b")")?;
                    ran_cleanups = true;
                } else {
                    self.value(system, nodes, c, t)?;
                }
            } else if is_head(system, nodes, c, b"local")? {
                if self.local_declaration(system, nodes, c)? {
                    opened += 1;
                }
            } else {
                self.statement(system, nodes, c)?;
            }
            c = next(system, nodes, c)?;
        }
        if !ran_cleanups {
            self.emit_cleanups(system, saved_locals)?;
        }
        self.closes(system, opened)?;
        self.local_count = saved_locals;
        self.w(system, b")")
    }
}

pub fn bits(name: &[u8]) -> Option<(u8, u8)> {
    let rest = name.strip_prefix(b"__builtin_")?;
    let (op, suffix) = if let Some(r) = rest.strip_prefix(b"clz") {
        (b'c', r)
    } else if let Some(r) = rest.strip_prefix(b"ctz") {
        (b't', r)
    } else if let Some(r) = rest.strip_prefix(b"popcount") {
        (b'p', r)
    } else {
        let r = rest.strip_prefix(b"ffs")?;
        (b'f', r)
    };
    match suffix {
        b"" => Some((op, 0)),
        b"l" => Some((op, 1)),
        b"ll" => Some((op, 2)),
        b"g" => Some((op, 3)),
        _ => None,
    }
}

pub fn checked(name: &[u8]) -> Option<(&'static [u8], u8, bool)> {
    let rest = name
        .strip_prefix(b"__builtin_")?
        .strip_suffix(b"_overflow")?;
    let (signed, rest) = match rest.first() {
        Some(b's') if rest.len() > 3 && rest[1] != b'u' => (Some(true), &rest[1..]),
        Some(b'u') => (Some(false), &rest[1..]),
        _ => (None, rest),
    };
    let (op, size): (&'static [u8], &[u8]) = if let Some(r) = rest.strip_prefix(b"add") {
        (b"add", r)
    } else if let Some(r) = rest.strip_prefix(b"sub") {
        (b"sub", r)
    } else {
        let r = rest.strip_prefix(b"mul")?;
        (b"mul", r)
    };
    match (signed, size) {
        (None, b"") => Some((op, 0, false)),
        (Some(s), b"") => Some((op, 1, s)),
        (Some(s), b"l") => Some((op, 2, s)),
        (Some(s), b"ll") => Some((op, 3, s)),
        _ => None,
    }
}

pub fn immediate_constraint(c: &[u8]) -> bool {
    c.len() == 1 && (c[0] == b'i' || c[0] == b'n' || c[0] == b'I' || c[0] == b'K' || c[0] == b'J')
}

pub fn library(name: &[u8]) -> Option<&'static [u8]> {
    match name {
        b"__builtin_memcpy" => Some(b"memcpy"),
        b"__builtin_mempcpy" => Some(b"mempcpy"),
        b"__builtin_memmove" => Some(b"memmove"),
        b"__builtin_memset" => Some(b"memset"),
        b"__builtin_memcmp" => Some(b"memcmp"),
        b"__builtin_memchr" => Some(b"memchr"),
        b"__builtin_rawmemchr" => Some(b"rawmemchr"),
        b"__builtin_bzero" => Some(b"bzero"),
        b"__builtin_strcpy" => Some(b"strcpy"),
        b"__builtin_stpcpy" => Some(b"stpcpy"),
        b"__builtin_strncpy" => Some(b"strncpy"),
        b"__builtin_stpncpy" => Some(b"stpncpy"),
        b"__builtin_strcat" => Some(b"strcat"),
        b"__builtin_strncat" => Some(b"strncat"),
        b"__builtin_strcmp" => Some(b"strcmp"),
        b"__builtin_strncmp" => Some(b"strncmp"),
        b"__builtin_strchr" => Some(b"strchr"),
        b"__builtin_strrchr" => Some(b"strrchr"),
        b"__builtin_strlen" => Some(b"strlen"),
        b"__builtin_strnlen" => Some(b"strnlen"),
        b"__builtin_abort" => Some(b"abort"),
        _ => None,
    }
}

fn bits_lit(text: &mut [u8; 128], u: &[u8], n: &[u8]) -> usize {
    let parts: [&[u8]; 5] = [b" (the ", u, b" ", n, b")"];
    let mut l = 0;
    let mut i = 0;
    while i < parts.len() {
        let part = parts[i];
        text[l..l + part.len()].copy_from_slice(part);
        l += part.len();
        i += 1;
    }
    l
}

fn checked_integer(me: &Typing, t: u32) -> Option<(u64, bool)> {
    let t = me.types.plain(t);
    let e = me.types.get(t);
    if e.kind == Kind::Int && e.size <= 8 && !e.intcap {
        Some((e.size, e.signed))
    } else {
        None
    }
}

fn library_special(name: &[u8]) -> bool {
    match name {
        b"setjmp" | b"_setjmp" | b"sigsetjmp" | b"__sigsetjmp" | b"longjmp" | b"_longjmp"
        | b"siglongjmp" | b"fegetround" | b"fesetround" | b"fetestexcept" | b"feclearexcept"
        | b"alloca" => true,
        _ => false,
    }
}

fn special(name: &[u8]) -> bool {
    if bits(name).is_some() || checked(name).is_some() || library_special(name) {
        return true;
    }
    match name {
        b"__builtin_bswap16"
        | b"__builtin_bswap32"
        | b"__builtin_bswap64"
        | b"__builtin_expect"
        | b"__builtin_constant_p"
        | b"__builtin_object_size"
        | b"__builtin_dynamic_object_size"
        | b"__builtin_unreachable"
        | b"__builtin_trap"
        | b"__builtin_assume"
        | b"__builtin_no_change_bounds"
        | b"__builtin_align_down"
        | b"__builtin_align_up"
        | b"__builtin_is_aligned"
        | b"__builtin_prefetch"
        | b"__builtin_choose_expr"
        | b"__builtin_setjmp"
        | b"__builtin_longjmp"
        | b"__builtin_va_start"
        | b"va_start"
        | b"__builtin_va_copy"
        | b"va_copy"
        | b"__builtin_va_end"
        | b"va_end"
        | b"__builtin_complex"
        | b"__builtin_isnan"
        | b"__builtin_isinf"
        | b"__builtin_isfinite"
        | b"__builtin_isinf_sign"
        | b"__builtin_huge_val"
        | b"__builtin_huge_valf"
        | b"__builtin_huge_vall"
        | b"__builtin_inf"
        | b"__builtin_inff"
        | b"__builtin_infl"
        | b"__builtin_nan"
        | b"__builtin_nanf"
        | b"__builtin_nanl"
        | b"__builtin_nans"
        | b"__builtin_nansf"
        | b"__builtin_nansl"
        | b"__builtin_signbit"
        | b"__builtin_signbitf"
        | b"__builtin_signbitl"
        | b"__builtin_copysign"
        | b"__builtin_copysignf"
        | b"__builtin_copysignl"
        | b"__builtin_addressof"
        | b"__builtin_launder"
        | b"__builtin_alloca"
        | b"__builtin_operator_new"
        | b"__builtin_operator_delete"
        | b"__builtin_return_address"
        | b"__builtin_frame_address"
        | b"__builtin_extract_return_addr"
        | b"__builtin_cheri_offset_get"
        | b"__builtin_cheri_offset_set" => true,
        _ => {
            crate::typing::builtins::capability(name).is_some()
                || crate::typing::atomics::atomic(name).is_some()
        }
    }
}
