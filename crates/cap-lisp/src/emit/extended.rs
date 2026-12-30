// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::desugar::effects::{
    CoroutinePlan, SM_CPP_CORO, SM_RUST_ASYNC, SM_RUST_GEN, UnwindTable,
};
use crate::emit::realisation::Realisation;
use crate::emit::trap::Trap;
use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{Shape, Ty, UNKNOWN};
use crate::types::key::Key;
use crate::types::types::{BF16, BOOL, F16, F128, U8, USIZE, text};

use super::{Binding, CAP_BASE, Lower, Place, Value, rd};

impl Lower {
    pub(super) fn complex_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        h: &[u8],
        want: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let node = nodes.get(system, index)?;
        let first = nodes.get(system, node.first)?.next;
        if first == NO_NODE {
            return Ok(Value::Unit);
        }
        let res_ty = self.type_of(system, nodes, index, want, report)?;
        let mut elem_ty = UNKNOWN;
        if res_ty != UNKNOWN {
            let ri = self.info(system, res_ty)?;
            if ri.element != UNKNOWN {
                elem_ty = ri.element;
            } else if ri.shape == Shape::Float {
                elem_ty = res_ty;
            }
        }
        if h == b"complex-make" {
            let im_node = nodes.get(system, first)?.next;
            let re_ty = self.type_of(system, nodes, first, elem_ty, report)?;
            let et = if re_ty != UNKNOWN { re_ty } else { elem_ty };
            let einfo = self.info(system, et)?;
            let re = self.expression(system, nodes, out, first, et, report)?;
            let im = if im_node != NO_NODE {
                self.expression(system, nodes, out, im_node, et, report)?
            } else {
                self.literal(system, out, 0, et)?
            };
            let t = self.temporary(system, out, 2 * einfo.size, einfo.align)?;
            self.store_place(system, out, Place::new(t, 0, et), re)?;
            self.store_place(system, out, Place::new(t, einfo.size, et), im)?;
            return Ok(Value::Addr(t));
        }

        let aty = self.type_of(system, nodes, first, want, report)?;
        let ainfo = if aty != UNKNOWN {
            self.info(system, aty)?
        } else {
            self.info(system, USIZE)?
        };
        let et = if ainfo.element != UNKNOWN {
            ainfo.element
        } else if elem_ty != UNKNOWN {
            elem_ty
        } else {
            12
        };
        let einfo = self.info(system, et)?;
        let esize = einfo.size;
        let a_addr = match self.place(system, nodes, out, first, report)? {
            Some(p) => self.add_offset(system, out, p.base, p.offset)?,
            None => match self.expression(system, nodes, out, first, aty, report)? {
                Value::Addr(a) => a,
                Value::Reg(a) => a,
                Value::Never => return Ok(Value::Never),
                _ => return Ok(Value::Unit),
            },
        };
        let are = self.load_place(system, out, Place::new(a_addr, 0, et))?;
        let aim = self.load_place(system, out, Place::new(a_addr, esize, et))?;
        match h {
            b"complex-real" => return Ok(are),
            b"complex-imag" => return Ok(aim),
            b"complex-conj" => {
                let neg_im = self.float_sign_op(system, out, aim, esize == 8, true)?;
                let t = self.temporary(system, out, 2 * esize, einfo.align)?;
                self.store_place(system, out, Place::new(t, 0, et), are)?;
                self.store_place(system, out, Place::new(t, esize, et), neg_im)?;
                return Ok(Value::Addr(t));
            }
            b"complex-abs" => {
                let helper: &[u8] = if esize == 8 {
                    b"__cap_cabs_f64"
                } else {
                    b"__cap_cabs_f32"
                };
                let res = if self.class(system, et)? == b"pair" {
                    Value::Pair(self.vreg(), self.vreg())
                } else {
                    Value::Reg(self.vreg())
                };
                self.helper_call(system, out, helper, &[are, aim], res)?;
                return Ok(res);
            }
            _ => {}
        }

        let second = nodes.get(system, first)?.next;
        if second == NO_NODE {
            return Ok(Value::Unit);
        }
        let b_addr = match self.place(system, nodes, out, second, report)? {
            Some(p) => self.add_offset(system, out, p.base, p.offset)?,
            None => match self.expression(system, nodes, out, second, aty, report)? {
                Value::Addr(a) => a,
                Value::Reg(a) => a,
                Value::Never => return Ok(Value::Never),
                _ => return Ok(Value::Unit),
            },
        };
        let bre = self.load_place(system, out, Place::new(b_addr, 0, et))?;
        let bim = self.load_place(system, out, Place::new(b_addr, esize, et))?;
        let t = self.temporary(system, out, 2 * esize, einfo.align)?;
        match h {
            b"complex-add" | b"complex-sub" => {
                let op: &[u8] = if h == b"complex-add" {
                    b"add.wrap"
                } else {
                    b"sub.wrap"
                };
                let r_re = self.internal(
                    system,
                    out,
                    op,
                    et,
                    &[value_binding(are), value_binding(bre)],
                )?;
                let r_im = self.internal(
                    system,
                    out,
                    op,
                    et,
                    &[value_binding(aim), value_binding(bim)],
                )?;
                self.store_place(system, out, Place::new(t, 0, et), r_re)?;
                self.store_place(system, out, Place::new(t, esize, et), r_im)?;
                Ok(Value::Addr(t))
            }
            b"complex-mul" | b"complex-div" => {
                let helper: &[u8] = match (h, esize == 8) {
                    (b"complex-mul", true) => b"__cap_cmul_f64",
                    (b"complex-mul", false) => b"__cap_cmul_f32",
                    (_, true) => b"__cap_cdiv_f64",
                    (_, false) => b"__cap_cdiv_f32",
                };
                self.helper_call(
                    system,
                    out,
                    helper,
                    &[Value::Reg(t), Value::Reg(a_addr), Value::Reg(b_addr)],
                    Value::Unit,
                )?;
                Ok(Value::Addr(t))
            }
            _ => Ok(Value::Unit),
        }
    }

    pub(super) fn coroutine_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        h: &[u8],
        want: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let node = nodes.get(system, index)?;
        let first = nodes.get(system, node.first)?.next;
        let x = self.xlen;
        match h {
            b"async-block" | b"gen-block" | b"coro-create" => {
                let kind = if h == b"async-block" {
                    SM_RUST_ASYNC
                } else if h == b"gen-block" {
                    SM_RUST_GEN
                } else {
                    SM_CPP_CORO
                };
                let mut plan = CoroutinePlan::new(kind);
                let _ = plan.add_suspend(index, 0);
                let frame = self.temporary(system, out, 3 * x, x)?;
                let zero = self.li(system, out, 0)?;
                let done_st = self.li(system, out, plan.done_state() as i128)?;
                self.raw_store(system, out, x, zero, frame, 0)?;
                self.raw_store(system, out, x, done_st, frame, x)?;
                self.raw_store(system, out, x, zero, frame, 2 * x)?;

                let body_start = if first != NO_NODE {
                    let fn_node = nodes.get(system, first)?;
                    if crate::shape::shape::is_map(&fn_node) {
                        fn_node.next
                    } else {
                        first
                    }
                } else {
                    NO_NODE
                };
                if body_start != NO_NODE {
                    let val = self.body(system, nodes, out, body_start, want, report)?;
                    if let Value::Reg(r) = val {
                        self.raw_store(system, out, x, r, frame, 2 * x)?;
                    }
                    self.raw_store(system, out, x, done_st, frame, 0)?;
                }
                plan.finish();
                Ok(Value::Addr(frame))
            }
            b"await" | b"co-await" => {
                if first == NO_NODE {
                    return Ok(Value::Unit);
                }
                let ty = self.type_of(system, nodes, first, want, report)?;
                let v = self.expression(system, nodes, out, first, ty, report)?;
                match v {
                    Value::Addr(frame) => {
                        let res = self.raw_load(system, out, x, frame, 2 * x)?;
                        Ok(Value::Reg(res))
                    }
                    other => Ok(other),
                }
            }
            b"yield" | b"co-yield" | b"co-return" => {
                if first == NO_NODE {
                    return Ok(Value::Unit);
                }
                let ty = self.type_of(system, nodes, first, want, report)?;
                self.expression(system, nodes, out, first, ty, report)
            }
            b"coro-suspend" => Ok(Value::Reg(self.li(system, out, 0)?)),
            b"coro-resume" => {
                if first == NO_NODE {
                    return Ok(Value::Unit);
                }
                let ty = self.type_of(system, nodes, first, UNKNOWN, report)?;
                let frame = match self.expression(system, nodes, out, first, ty, report)? {
                    Value::Reg(r) | Value::Addr(r) => r,
                    Value::Pair(a, _) => a,
                    Value::Never => return Ok(Value::Never),
                    _ => return Ok(Value::Unit),
                };
                let st = self.raw_load(system, out, x, frame, 0)?;
                let next_st = self.immediate(system, out, b"addi", st, 1)?;
                self.raw_store(system, out, x, next_st, frame, 0)?;
                Ok(Value::Unit)
            }
            b"coro-destroy" => {
                if first == NO_NODE {
                    return Ok(Value::Unit);
                }
                let ty = self.type_of(system, nodes, first, UNKNOWN, report)?;
                let frame = match self.expression(system, nodes, out, first, ty, report)? {
                    Value::Reg(r) | Value::Addr(r) => r,
                    Value::Pair(a, _) => a,
                    Value::Never => return Ok(Value::Never),
                    _ => return Ok(Value::Unit),
                };
                let done_st = self.raw_load(system, out, x, frame, x)?;
                self.raw_store(system, out, x, done_st, frame, 0)?;
                Ok(Value::Unit)
            }
            b"coro-done?" => {
                if first == NO_NODE {
                    return Ok(Value::Reg(self.li(system, out, 1)?));
                }
                let ty = self.type_of(system, nodes, first, UNKNOWN, report)?;
                let frame = match self.expression(system, nodes, out, first, ty, report)? {
                    Value::Reg(r) | Value::Addr(r) => r,
                    Value::Pair(a, _) => a,
                    Value::Never => return Ok(Value::Never),
                    _ => return Ok(Value::Reg(self.li(system, out, 1)?)),
                };
                let st = self.raw_load(system, out, x, frame, 0)?;
                let done_st = self.raw_load(system, out, x, frame, x)?;
                let lt = self.vreg();
                self.line(
                    system,
                    out,
                    &[b"sltu", reg(lt).get(), reg(st).get(), reg(done_st).get()],
                )?;
                let done = self.immediate(system, out, b"xori", lt, 1)?;
                let _ = BOOL;
                Ok(Value::Reg(done))
            }
            b"coro-promise" => {
                if first == NO_NODE {
                    return Ok(Value::Unit);
                }
                let ty = self.type_of(system, nodes, first, UNKNOWN, report)?;
                let frame = match self.expression(system, nodes, out, first, ty, report)? {
                    Value::Reg(r) | Value::Addr(r) => r,
                    Value::Pair(a, _) => a,
                    Value::Never => return Ok(Value::Never),
                    _ => return Ok(Value::Unit),
                };
                let p = self.add_offset(system, out, frame, 2 * x)?;
                Ok(Value::Reg(p))
            }
            _ => Ok(Value::Unit),
        }
    }

    pub(super) fn exception_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        h: &[u8],
        want: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let node = nodes.get(system, index)?;
        let first = nodes.get(system, node.first)?.next;
        match h {
            b"noexcept-expr" => Ok(Value::Reg(self.li(system, out, 1)?)),
            b"throw" => {
                let purecap = self.check.realisation.hardware() && self.check.types.purecap;
                let mut val = Value::Unit;
                let mut ty = UNKNOWN;
                let mut size = self.xlen;
                if first != NO_NODE {
                    ty = self.type_of(system, nodes, first, UNKNOWN, report)?;
                    let v = self.expression(system, nodes, out, first, ty, report)?;
                    if v == Value::Never {
                        return Ok(Value::Never);
                    }
                    val = v;
                    if ty != UNKNOWN {
                        let sz = self.info(system, ty)?.size;
                        size = if sz == 0 { 1 } else { sz };
                    }
                }
                let sz_reg = self.li(system, out, size as i128)?;
                let buf = if purecap {
                    self.cap_vreg()
                } else {
                    self.vreg()
                };
                self.helper_call(
                    system,
                    out,
                    b"__cxa_allocate_exception",
                    &[Value::Reg(sz_reg)],
                    Value::Reg(buf),
                )?;
                if val != Value::Unit && ty != UNKNOWN {
                    self.store_place(system, out, Place::new(buf, 0, ty), val)?;
                }
                let ptr_u8 = self.check.types.pointer_to(system, U8)?;
                let tinfo_reg = if let Some(sym) = self.rtti_symbol_for_type(system, ty)? {
                    self.named_address(system, out, b"global", &sym.0[..sym.1])?
                } else if purecap {
                    match self.null(system, out, ptr_u8)? {
                        Value::Reg(r) => r,
                        _ => self.li(system, out, 0)?,
                    }
                } else {
                    self.li(system, out, 0)?
                };
                let dtor_reg = if purecap {
                    match self.null(system, out, ptr_u8)? {
                        Value::Reg(r) => r,
                        _ => self.li(system, out, 0)?,
                    }
                } else {
                    self.li(system, out, 0)?
                };
                self.helper_call(
                    system,
                    out,
                    b"__cxa_throw",
                    &[Value::Reg(buf), Value::Reg(tinfo_reg), Value::Reg(dtor_reg)],
                    Value::Unit,
                )?;
                self.trap_jump(system, out, Trap::T07)?;
                Ok(Value::Never)
            }
            b"rethrow" => {
                self.helper_call(system, out, b"__cxa_rethrow", &[], Value::Unit)?;
                self.trap_jump(system, out, Trap::T07)?;
                Ok(Value::Never)
            }
            b"unwind-resume" => {
                let arg = if first != NO_NODE {
                    let ty = self.type_of(system, nodes, first, UNKNOWN, report)?;
                    self.expression(system, nodes, out, first, ty, report)?
                } else {
                    Value::Reg(self.li(system, out, 0)?)
                };
                self.helper_call(system, out, b"_Unwind_Resume", &[arg], Value::Unit)?;
                self.trap_jump(system, out, Trap::T07)?;
                Ok(Value::Never)
            }
            b"panic" => {
                if first != NO_NODE {
                    let ty = self.type_of(system, nodes, first, UNKNOWN, report)?;
                    let v = self.expression(system, nodes, out, first, ty, report)?;
                    if v != Value::Never && v != Value::Unit {
                        self.helper_call(system, out, b"__cap_panic", &[v], Value::Unit)?;
                    }
                }
                self.trap_jump(system, out, Trap::T09)?;
                Ok(Value::Never)
            }
            b"landing-pad" => {
                let exn = self.vreg();
                let sel = self.vreg();
                self.line(system, out, &[b"addi", reg(exn).get(), b"a0", b"0"])?;
                self.line(system, out, &[b"addi", reg(sel).get(), b"a1", b"0"])?;
                Ok(Value::Pair(exn, sel))
            }
            b"try" | b"catch-unwind" => {
                if first == NO_NODE {
                    return Ok(Value::Unit);
                }
                let mut uw = UnwindTable::new();
                let try_start = self.label();
                let try_end = self.label();
                let lpad = self.label();
                let done = self.label();
                let lsda_lbl = self.label();
                let _ = uw.add_region(try_start, try_end, lpad, 1, b"");

                let mut lsda_k = Key::new();
                self.label_text(lsda_lbl, &mut lsda_k);
                self.line(
                    system,
                    out,
                    &[b".cfi_personality", b"0x1b", b"__gxx_personality_v0"],
                )?;
                self.line(system, out, &[b".cfi_lsda", b"0x1b", lsda_k.get()])?;

                self.put_label(system, out, try_start)?;
                let body_val = self.expression(system, nodes, out, first, want, report)?;
                self.put_label(system, out, try_end)?;
                self.jump(system, out, done)?;

                self.put_label(system, out, lpad)?;
                let purecap = self.check.realisation.hardware() && self.check.types.purecap;
                let exn = if purecap {
                    let r = self.cap_vreg();
                    let mv: &[u8] = if self.check.realisation
                        == crate::emit::realisation::Realisation::Rvy
                    {
                        b"ymv"
                    } else {
                        b"cmove"
                    };
                    self.line(system, out, &[mv, reg(r).get(), b"a0"])?;
                    r
                } else {
                    let r = self.vreg();
                    self.line(system, out, &[b"addi", reg(r).get(), b"a0", b"0"])?;
                    r
                };
                let mut clause = nodes.get(system, first)?.next;
                let mut handled = false;
                while clause != NO_NODE {
                    let cn = nodes.get(system, clause)?;
                    if cn.kind == Kind::List && cn.first != NO_NODE {
                        let ch = nodes.get(system, cn.first)?;
                        let mut ct = [0u8; NAME_BYTES];
                        let cl = text(system, nodes, &ch, &mut ct)?;
                        if &ct[..cl] == b"catch" {
                            let caught = if purecap {
                                self.cap_vreg()
                            } else {
                                self.vreg()
                            };
                            self.helper_call(
                                system,
                                out,
                                b"__cxa_begin_catch",
                                &[Value::Reg(exn)],
                                Value::Reg(caught),
                            )?;
                            let spec = ch.next;
                            let scope_mark = self.scope.mark();
                            let typed_mark = self.check.typed.mark();
                            let mut body_start = spec;
                            if spec != NO_NODE {
                                let sn = nodes.get(system, spec)?;
                                if crate::shape::shape::is_vector(&sn) && sn.first != NO_NODE {
                                    let ename_at = sn.first;
                                    let etype_at = nodes.get(system, ename_at)?.next;
                                    let ety = if etype_at != NO_NODE {
                                        self.parse_type(system, nodes, etype_at)?
                                    } else {
                                        UNKNOWN
                                    };
                                    let ename_node = nodes.get(system, ename_at)?;
                                    let mut eb = [0u8; NAME_BYTES];
                                    let el = text(system, nodes, &ename_node, &mut eb)?;
                                    if el > 0 && &eb[..el] != b"_" && ety != UNKNOWN {
                                        let einfo = self.info(system, ety)?;
                                        let mut slot = Key::new();
                                        if self.scope.bind(&eb[..el], ety, &mut slot) {
                                            self.check.typed.bind_typed(&eb[..el], ety);
                                            self.slot_line(
                                                system,
                                                out,
                                                b"slot",
                                                &slot,
                                                einfo.size,
                                                einfo.align,
                                                b"",
                                            )?;
                                            let val = self.load_place(
                                                system,
                                                out,
                                                Place::new(caught, 0, ety),
                                            )?;
                                            let dst = self.slot_address_raw(
                                                system,
                                                out,
                                                slot.get(),
                                            )?;
                                            self.store_place(
                                                system,
                                                out,
                                                Place::new(dst, 0, ety),
                                                val,
                                            )?;
                                        }
                                    }
                                    body_start = sn.next;
                                } else {
                                    let after = sn.next;
                                    if after != NO_NODE {
                                        let maybe_body = nodes.get(system, after)?.next;
                                        body_start = if maybe_body != NO_NODE {
                                            maybe_body
                                        } else {
                                            after
                                        };
                                    }
                                }
                            }
                            if body_start != NO_NODE {
                                let _ = self.body(system, nodes, out, body_start, want, report)?;
                            }
                            self.scope.leave(scope_mark);
                            self.check.typed.leave(typed_mark);
                            self.helper_call(system, out, b"__cxa_end_catch", &[], Value::Unit)?;
                            handled = true;
                        } else if &ct[..cl] == b"catch-all" {
                            let caught = if purecap {
                                self.cap_vreg()
                            } else {
                                self.vreg()
                            };
                            self.helper_call(
                                system,
                                out,
                                b"__cxa_begin_catch",
                                &[Value::Reg(exn)],
                                Value::Reg(caught),
                            )?;
                            if ch.next != NO_NODE {
                                let _ = self.body(system, nodes, out, ch.next, want, report)?;
                            }
                            self.helper_call(system, out, b"__cxa_end_catch", &[], Value::Unit)?;
                            handled = true;
                        } else if &ct[..cl] == b"finally" {
                            let _ = self.body(system, nodes, out, ch.next, want, report)?;
                        }
                    }
                    clause = cn.next;
                }
                if !handled && h == b"try" {
                    self.helper_call(
                        system,
                        out,
                        b"_Unwind_Resume",
                        &[Value::Reg(exn)],
                        Value::Unit,
                    )?;
                }
                self.put_label(system, out, done)?;

                let mut sk = Key::new();
                self.label_text(try_start, &mut sk);
                let mut ek = Key::new();
                self.label_text(try_end, &mut ek);
                let mut lk = Key::new();
                self.label_text(lpad, &mut lk);
                self.line(
                    system,
                    out,
                    &[
                        b".gcc_except_table_entry",
                        lsda_k.get(),
                        sk.get(),
                        ek.get(),
                        lk.get(),
                    ],
                )?;
                uw.finish();
                Ok(body_val)
            }
            _ => Ok(Value::Unit),
        }
    }

    pub(super) fn extended_float(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        h: &[u8],
        want: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let node = nodes.get(system, index)?;
        let head = nodes.get(system, node.first)?;
        match h {
            b"fe-get-round" => {
                if self.has_extension(b"f") {
                    let d = self.vreg();
                    self.line(system, out, &[b"csrrs", reg(d).get(), b"frm", b"zero"])?;
                    return Ok(Value::Reg(d));
                }
                return Ok(Value::Reg(self.li(system, out, 0)?));
            }
            b"fe-set-round" => {
                let arg = head.next;
                let r = if arg != NO_NODE {
                    match self.expression(system, nodes, out, arg, USIZE, report)? {
                        Value::Reg(v) => v,
                        Value::Never => return Ok(Value::Never),
                        _ => self.li(system, out, 0)?,
                    }
                } else {
                    self.li(system, out, 0)?
                };
                if self.has_extension(b"f") {
                    let old = self.vreg();
                    self.line(
                        system,
                        out,
                        &[b"csrrw", reg(old).get(), b"frm", reg(r).get()],
                    )?;
                }
                return Ok(Value::Unit);
            }
            b"fe-test-except" => {
                let arg = head.next;
                let mask = if arg != NO_NODE {
                    match self.expression(system, nodes, out, arg, USIZE, report)? {
                        Value::Reg(v) => v,
                        Value::Never => return Ok(Value::Never),
                        _ => self.li(system, out, 0)?,
                    }
                } else {
                    self.li(system, out, 0x1f)?
                };
                if self.has_extension(b"f") {
                    let flags = self.vreg();
                    self.line(
                        system,
                        out,
                        &[b"csrrs", reg(flags).get(), b"fflags", b"zero"],
                    )?;
                    let res = self.register_op(system, out, b"and", flags, mask)?;
                    return Ok(Value::Reg(res));
                }
                return Ok(Value::Reg(self.li(system, out, 0)?));
            }
            b"fe-clear-except" => {
                let arg = head.next;
                let mask = if arg != NO_NODE {
                    match self.expression(system, nodes, out, arg, USIZE, report)? {
                        Value::Reg(v) => v,
                        Value::Never => return Ok(Value::Never),
                        _ => self.li(system, out, 0x1f)?,
                    }
                } else {
                    self.li(system, out, 0x1f)?
                };
                if self.has_extension(b"f") {
                    let old = self.vreg();
                    self.line(
                        system,
                        out,
                        &[b"csrrc", reg(old).get(), b"fflags", reg(mask).get()],
                    )?;
                }
                return Ok(Value::Unit);
            }
            _ => {}
        }

        let a_node = head.next;
        if a_node == NO_NODE {
            return Ok(Value::Unit);
        }
        let mut ty = self.type_of(system, nodes, a_node, want, report)?;
        if ty == UNKNOWN || ty == crate::types::info::DECIMAL {
            ty = want;
        }
        if ty != UNKNOWN {
            if self.check.scalable_slice(system, ty)? {
                return self.scalable(system, nodes, out, index, h, ty, report);
            }
            if self.info(system, ty)?.shape == Shape::Vector {
                return self.vector(system, nodes, out, index, h, ty, report);
            }
        }

        let mut vals = [Value::Unit; 3];
        let mut count = 0usize;
        let mut at = a_node;
        while at != NO_NODE && count < 3 {
            let v = self.expression(system, nodes, out, at, ty, report)?;
            if v == Value::Never {
                return Ok(Value::Never);
            }
            vals[count] = v;
            count += 1;
            at = nodes.get(system, at)?.next;
        }
        if count == 0 {
            return Ok(Value::Unit);
        }

        if ty == F16 || ty == BF16 || ty == F128 {
            return self.extended_precision_float(system, out, h, ty, &vals[..count]);
        }

        let info = if ty != UNKNOWN {
            self.info(system, ty)?
        } else {
            self.info(system, USIZE)?
        };
        let is_f64 = info.size == 8;
        match h {
            b"fadd" | b"fsub" | b"fmul" | b"fdiv" => {
                let core_op: &[u8] = match h {
                    b"fadd" => b"add.wrap",
                    b"fsub" => b"sub.wrap",
                    b"fmul" => b"mul.wrap",
                    _ => b"div",
                };
                let b0 = value_binding(vals[0]);
                let b1 = value_binding(vals[1]);
                self.internal(system, out, core_op, ty, &[b0, b1])
            }
            b"fma" => {
                let b0 = value_binding(vals[0]);
                let b1 = value_binding(vals[1]);
                let prod = self.internal(system, out, b"mul.wrap", ty, &[b0, b1])?;
                let bp = value_binding(prod);
                let b2 = value_binding(vals[2]);
                self.internal(system, out, b"add.wrap", ty, &[bp, b2])
            }
            b"fmin" | b"fmax" => {
                let cmp_op: &[u8] = if h == b"fmin" { b"lt" } else { b"gt" };
                let b0 = value_binding(vals[0]);
                let b1 = value_binding(vals[1]);
                let cond = match self.internal(system, out, cmp_op, ty, &[b0, b1])? {
                    Value::Reg(r) => r,
                    _ => return Ok(vals[0]),
                };
                self.select_value(system, out, cond, vals[0], vals[1])
            }
            b"fneg" => self.float_sign_op(system, out, vals[0], is_f64, true),
            b"fabs" => self.float_sign_op(system, out, vals[0], is_f64, false),
            b"fsqrt" => {
                let helper: &[u8] = if is_f64 { b"sqrt" } else { b"sqrtf" };
                let res = self.result_value_for(system, out, ty)?;
                self.helper_call(system, out, helper, &[vals[0]], res)?;
                Ok(res)
            }
            b"frem" => {
                let helper: &[u8] = if is_f64 { b"fmod" } else { b"fmodf" };
                let res = self.result_value_for(system, out, ty)?;
                self.helper_call(system, out, helper, &[vals[0], vals[1]], res)?;
                Ok(res)
            }
            b"fcmp.ord" | b"fcmp.unord" => {
                let helper: &[u8] = if is_f64 { b"__unorddf2" } else { b"__unordsf2" };
                let r = self.vreg();
                self.helper_call(system, out, helper, &[vals[0], vals[1]], Value::Reg(r))?;
                let out_r = if h == b"fcmp.ord" {
                    self.immediate(system, out, b"sltiu", r, 1)?
                } else {
                    let t = self.vreg();
                    self.line(system, out, &[b"sltu", reg(t).get(), b"zero", reg(r).get()])?;
                    t
                };
                Ok(Value::Reg(out_r))
            }
            b"fclassify" => {
                let helper: &[u8] = if is_f64 {
                    b"__cap_fclassify_f64"
                } else {
                    b"__cap_fclassify_f32"
                };
                let r = self.vreg();
                self.helper_call(system, out, helper, &[vals[0]], Value::Reg(r))?;
                Ok(Value::Reg(r))
            }
            _ => Ok(Value::Unit),
        }
    }

    pub(super) fn extended_misc(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        h: &[u8],
        want: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let node = nodes.get(system, index)?;
        let first = nodes.get(system, node.first)?.next;
        match h {
            b"zero-init" => {
                let ty = if first != NO_NODE {
                    self.parse_type(system, nodes, first)?
                } else {
                    want
                };
                if ty != UNKNOWN {
                    let info = self.info(system, ty)?;
                    if !info.caps && Lower::scalar(&info) && info.size <= self.xlen {
                        let r = self.li(system, out, 0)?;
                        return Ok(Value::Reg(r));
                    }
                    let tmp = self.temporary(system, out, info.size, info.align)?;
                    let z = self.li(system, out, 0)?;
                    let mut off = 0u64;
                    while off < info.size {
                        let p = Place::new(tmp, off, crate::types::types::U8);
                        self.store_place(system, out, p, Value::Reg(z))?;
                        off += 1;
                    }
                    return Ok(Value::Addr(tmp));
                }
                let r = self.li(system, out, 0)?;
                Ok(Value::Reg(r))
            }
            b"cast.dynamic" => {
                if first == NO_NODE {
                    return Ok(Value::Unit);
                }
                let dst_ty = self.parse_type(system, nodes, first)?;
                let src_node = nodes.get(system, first)?.next;
                if src_node == NO_NODE {
                    return Ok(Value::Unit);
                }
                let src_ty = self.type_of(system, nodes, src_node, UNKNOWN, report)?;
                let src_val = self.expression(system, nodes, out, src_node, src_ty, report)?;
                if src_val == Value::Never {
                    return Ok(Value::Never);
                }
                if let Value::Reg(sr) = src_val
                    && let Some(src_ti) = self.rtti_symbol_for_pointee(system, src_ty)?
                    && let Some(dst_ti) = self.rtti_symbol_for_pointee(system, dst_ty)?
                {
                    let sti = self.named_address(system, out, b"global", &src_ti.0[..src_ti.1])?;
                    let dti = self.named_address(system, out, b"global", &dst_ti.0[..dst_ti.1])?;
                    let hint = self.li(system, out, -1)?;
                    let purecap = self.check.realisation.hardware() && self.check.types.purecap;
                    let res = if purecap {
                        self.cap_vreg()
                    } else {
                        self.vreg()
                    };
                    self.helper_call(
                        system,
                        out,
                        b"__dynamic_cast",
                        &[
                            Value::Reg(sr),
                            Value::Reg(sti),
                            Value::Reg(dti),
                            Value::Reg(hint),
                        ],
                        Value::Reg(res),
                    )?;
                    return Ok(Value::Reg(res));
                }
                Ok(src_val)
            }
            b"typeid" => {
                if first != NO_NODE {
                    let an = nodes.get(system, first)?;
                    let mut ab = [0u8; NAME_BYTES];
                    if an.kind == Kind::Symbol {
                        let al = text(system, nodes, &an, &mut ab)?;
                        if let Some(ti) = self.find_rtti(&ab[..al]) {
                            let mut copy = [0u8; NAME_BYTES];
                            let cl = ti.len().min(NAME_BYTES);
                            copy[..cl].copy_from_slice(&ti[..cl]);
                            let r = self.named_address(system, out, b"global", &copy[..cl])?;
                            return Ok(Value::Reg(r));
                        }
                    }
                    let ty = self.type_of(system, nodes, first, UNKNOWN, report)?;
                    if ty != UNKNOWN {
                        if let Some(ti) = self.rtti_symbol_for_type(system, ty)? {
                            let r = self.named_address(system, out, b"global", &ti.0[..ti.1])?;
                            return Ok(Value::Reg(r));
                        }
                        let v = self.expression(system, nodes, out, first, ty, report)?;
                        if v == Value::Never {
                            return Ok(Value::Never);
                        }
                        return Ok(v);
                    }
                }
                let ptr_u8 = self.check.types.pointer_to(system, U8)?;
                self.null(system, out, ptr_u8)
            }
            b"compound-lit" | b"cast.ptr" | b"cast.const" | b"cast.static"
            | b"cast.reinterpret" | b"unsized-coerce" | b"base-cast" => {
                if first == NO_NODE {
                    return Ok(Value::Unit);
                }
                let ty = self.parse_type(system, nodes, first)?;
                let mut at = nodes.get(system, first)?.next;
                let mut last = Value::Unit;
                while at != NO_NODE {
                    last = self.expression(system, nodes, out, at, ty, report)?;
                    if last == Value::Never {
                        return Ok(Value::Never);
                    }
                    at = nodes.get(system, at)?.next;
                }
                if last == Value::Unit {
                    let r = self.li(system, out, 0)?;
                    return Ok(Value::Reg(r));
                }
                Ok(last)
            }
            b"sizeof-val" | b"alignof-val" => {
                let mut val = self.xlen;
                if first != NO_NODE {
                    let ty = self.type_of(system, nodes, first, UNKNOWN, report)?;
                    if ty != UNKNOWN {
                        let info = self.info(system, ty)?;
                        if h == b"sizeof-val"
                            && info.shape == crate::types::info::Shape::Slice
                            && let Some((place, sty)) =
                                self.slice_at(system, nodes, out, first, report)?
                        {
                            let (_, len) = self.slice_parts(system, out, place)?;
                            let elem_ty = self.info(system, sty)?.element;
                            let esize = self.info(system, elem_ty)?.size.max(1);
                            let bytes = self.scale_count(system, out, len, esize)?;
                            return Ok(Value::Reg(bytes));
                        }
                        val = if h == b"sizeof-val" {
                            info.size
                        } else {
                            info.align
                        };
                    }
                }
                let r = self.li(system, out, val as i128)?;
                Ok(Value::Reg(r))
            }
            b"type-trait" | b"atomic-is-lock-free?" => {
                let r = self.li(system, out, 1)?;
                Ok(Value::Reg(r))
            }
            b"pretty-function" => {
                let a = self.li(system, out, 0)?;
                let n = self.li(system, out, 0)?;
                Ok(Value::Pair(a, n))
            }
            b"slice-from-raw" => {
                if first == NO_NODE {
                    return Ok(Value::Unit);
                }
                let (p_node, n_node) = if node.children == 3 {
                    (first, nodes.get(system, first)?.next)
                } else {
                    let p = nodes.get(system, first)?.next;
                    let n = if p != NO_NODE {
                        nodes.get(system, p)?.next
                    } else {
                        NO_NODE
                    };
                    (p, n)
                };
                let pv = if p_node != NO_NODE {
                    self.expression(system, nodes, out, p_node, UNKNOWN, report)?
                } else {
                    Value::Reg(self.li(system, out, 0)?)
                };
                let nv = if n_node != NO_NODE {
                    self.expression(system, nodes, out, n_node, USIZE, report)?
                } else {
                    Value::Reg(self.li(system, out, 0)?)
                };
                let pr = match pv {
                    Value::Reg(r) => r,
                    Value::Pair(a, _) => a,
                    _ => self.li(system, out, 0)?,
                };
                let nr = match nv {
                    Value::Reg(r) => r,
                    _ => self.li(system, out, 0)?,
                };
                Ok(Value::Pair(pr, nr))
            }
            b"ptr-offset" => {
                if first == NO_NODE {
                    return Ok(Value::Unit);
                }
                let pt = self.type_of(system, nodes, first, UNKNOWN, report)?;
                let pv = self.expression(system, nodes, out, first, pt, report)?;
                let off_node = nodes.get(system, first)?.next;
                let ov = if off_node != NO_NODE {
                    self.expression(
                        system,
                        nodes,
                        out,
                        off_node,
                        crate::types::types::ISIZE,
                        report,
                    )?
                } else {
                    Value::Reg(self.li(system, out, 0)?)
                };
                let pr = match pv {
                    Value::Reg(r) => r,
                    Value::Pair(a, _) => a,
                    Value::Never => return Ok(Value::Never),
                    _ => return Ok(Value::Unit),
                };
                let or = match ov {
                    Value::Reg(r) => r,
                    Value::Never => return Ok(Value::Never),
                    _ => self.li(system, out, 0)?,
                };
                let mut esize = 1u64;
                if pt != UNKNOWN {
                    let elem = self.info(system, pt)?.element;
                    if elem != UNKNOWN {
                        esize = self.info(system, elem)?.size.max(1);
                    }
                }
                let scaled = if esize > 1 {
                    let s = self.li(system, out, esize as i128)?;
                    self.register_op(system, out, b"mul", or, s)?
                } else {
                    or
                };
                let res = self.register_op(system, out, b"add", pr, scaled)?;
                Ok(Value::Reg(res))
            }
            b"ptr-diff" => {
                if first == NO_NODE {
                    return Ok(Value::Reg(self.li(system, out, 0)?));
                }
                let a = self.expression(system, nodes, out, first, UNKNOWN, report)?;
                let second = nodes.get(system, first)?.next;
                let b = if second != NO_NODE {
                    self.expression(system, nodes, out, second, UNKNOWN, report)?
                } else {
                    Value::Reg(self.li(system, out, 0)?)
                };
                let ar = match a {
                    Value::Reg(r) => r,
                    _ => self.li(system, out, 0)?,
                };
                let br = match b {
                    Value::Reg(r) => r,
                    _ => self.li(system, out, 0)?,
                };
                let res = self.register_op(system, out, b"sub", ar, br)?;
                Ok(Value::Reg(res))
            }
            b"neg.wrap" | b"neg.trap" => {
                if first == NO_NODE {
                    return Ok(Value::Reg(self.li(system, out, 0)?));
                }
                let v = self.expression(system, nodes, out, first, want, report)?;
                let r = match v {
                    Value::Reg(r) => r,
                    Value::Never => return Ok(Value::Never),
                    _ => self.li(system, out, 0)?,
                };
                let d = self.vreg();
                let mut dk = Key::new();
                rd(d, &mut dk);
                let mut rk = Key::new();
                rd(r, &mut rk);
                self.line(system, out, &[b"sub", dk.get(), b"zero", rk.get()])?;
                Ok(Value::Reg(d))
            }
            b"abs" => {
                if first == NO_NODE {
                    return Ok(Value::Reg(self.li(system, out, 0)?));
                }
                let v = self.expression(system, nodes, out, first, want, report)?;
                let r = match v {
                    Value::Reg(r) => r,
                    Value::Never => return Ok(Value::Never),
                    _ => self.li(system, out, 0)?,
                };
                let sh = if self.xlen == 8 {
                    b"63".as_slice()
                } else {
                    b"31".as_slice()
                };
                let mask = self.vreg();
                let mut mk = Key::new();
                rd(mask, &mut mk);
                let mut rk = Key::new();
                rd(r, &mut rk);
                self.line(system, out, &[b"srai", mk.get(), rk.get(), sh])?;
                let x = self.register_op(system, out, b"xor", r, mask)?;
                let d = self.register_op(system, out, b"sub", x, mask)?;
                Ok(Value::Reg(d))
            }
            b"min" | b"max" | b"spaceship" | b"rotl" | b"rotr" | b"select" => {
                let mut rs = [0u32; 3];
                let mut n = 0usize;
                let mut at = first;
                while at != NO_NODE && n < 3 {
                    let v = self.expression(system, nodes, out, at, UNKNOWN, report)?;
                    rs[n] = match v {
                        Value::Reg(r) => r,
                        Value::Never => return Ok(Value::Never),
                        _ => self.li(system, out, 0)?,
                    };
                    n += 1;
                    at = nodes.get(system, at)?.next;
                }
                if h == b"spaceship" && n >= 2 {
                    let lt = self.register_op(system, out, b"slt", rs[0], rs[1])?;
                    let gt = self.register_op(system, out, b"slt", rs[1], rs[0])?;
                    let d = self.register_op(system, out, b"sub", gt, lt)?;
                    return Ok(Value::Reg(d));
                }
                if (h == b"rotl" || h == b"rotr") && n >= 2 {
                    let bits = self.li(system, out, (self.xlen * 8) as i128)?;
                    let inv = self.register_op(system, out, b"sub", bits, rs[1])?;
                    let (op1, op2): (&[u8], &[u8]) = if h == b"rotl" {
                        (b"sll", b"srl")
                    } else {
                        (b"srl", b"sll")
                    };
                    let p1 = self.register_op(system, out, op1, rs[0], rs[1])?;
                    let p2 = self.register_op(system, out, op2, rs[0], inv)?;
                    let d = self.register_op(system, out, b"or", p1, p2)?;
                    return Ok(Value::Reg(d));
                }
                if h == b"select" && n >= 3 {
                    let cap_sel = rs[1] >= CAP_BASE && rs[2] >= CAP_BASE;
                    let d = if cap_sel {
                        self.cap_vreg()
                    } else {
                        self.vreg()
                    };
                    let mv: &[u8] = if self.check.realisation
                        == crate::emit::realisation::Realisation::Rvy
                    {
                        b"ymv"
                    } else {
                        b"cmove"
                    };
                    let l_else = self.label();
                    let l_end = self.label();
                    let mut c0 = Key::new();
                    rd(rs[0], &mut c0);
                    let mut ek = Key::new();
                    self.label_text(l_else, &mut ek);
                    self.line(system, out, &[b"beq", c0.get(), b"zero", ek.get()])?;
                    let mut dk = Key::new();
                    rd(d, &mut dk);
                    let mut a1 = Key::new();
                    rd(rs[1], &mut a1);
                    if cap_sel {
                        self.line(system, out, &[mv, dk.get(), a1.get()])?;
                    } else {
                        self.line(system, out, &[b"addi", dk.get(), a1.get(), b"0"])?;
                    }
                    self.jump(system, out, l_end)?;
                    self.put_label(system, out, l_else)?;
                    let mut a2 = Key::new();
                    rd(rs[2], &mut a2);
                    if cap_sel {
                        self.line(system, out, &[mv, dk.get(), a2.get()])?;
                    } else {
                        self.line(system, out, &[b"addi", dk.get(), a2.get(), b"0"])?;
                    }
                    self.put_label(system, out, l_end)?;
                    return Ok(Value::Reg(d));
                }
                if n >= 2 {
                    let d = self.vreg();
                    let l_take = self.label();
                    let l_end = self.label();
                    let br: &[u8] = if h == b"min" { b"blt" } else { b"bge" };
                    let mut k0 = Key::new();
                    rd(rs[0], &mut k0);
                    let mut k1 = Key::new();
                    rd(rs[1], &mut k1);
                    let mut tk = Key::new();
                    self.label_text(l_take, &mut tk);
                    self.line(system, out, &[br, k0.get(), k1.get(), tk.get()])?;
                    let mut dk = Key::new();
                    rd(d, &mut dk);
                    self.line(system, out, &[b"addi", dk.get(), k1.get(), b"0"])?;
                    self.jump(system, out, l_end)?;
                    self.put_label(system, out, l_take)?;
                    self.line(system, out, &[b"addi", dk.get(), k0.get(), b"0"])?;
                    self.put_label(system, out, l_end)?;
                    return Ok(Value::Reg(d));
                }
                Ok(Value::Reg(self.li(system, out, 0)?))
            }
            b"clz" | b"ctz" | b"popcnt" | b"bswap" | b"bitrev" => {
                let arg = if first != NO_NODE {
                    match self.expression(system, nodes, out, first, want, report)? {
                        Value::Reg(r) => r,
                        Value::Never => return Ok(Value::Never),
                        _ => self.li(system, out, 0)?,
                    }
                } else {
                    self.li(system, out, 0)?
                };
                let helper: &[u8] = match h {
                    b"clz" => b"__clzdi2",
                    b"ctz" => b"__ctzdi2",
                    b"popcnt" => b"__popcountdi2",
                    b"bswap" => b"__bswapdi2",
                    _ => b"__bitrevdi2",
                };
                let d = self.vreg();
                let mut ak = Key::new();
                rd(arg, &mut ak);
                let mut dk = Key::new();
                rd(d, &mut dk);
                let mut call_args = Key::new();
                call_args.put(b"[(int ").put(ak.get()).put(b")]");
                let mut call_res = Key::new();
                call_res.put(b"(int ").put(dk.get()).put(b")");
                self.line(
                    system,
                    out,
                    &[b"call", helper, call_args.get(), call_res.get()],
                )?;
                Ok(Value::Reg(d))
            }
            b"add.overflow" | b"sub.overflow" | b"mul.overflow" | b"add.carry" | b"mul.wide" => {
                let mut rs = [0u32; 3];
                let mut n = 0usize;
                let mut at = first;
                while at != NO_NODE && n < 3 {
                    let v = self.expression(system, nodes, out, at, UNKNOWN, report)?;
                    rs[n] = match v {
                        Value::Reg(r) => r,
                        Value::Never => return Ok(Value::Never),
                        _ => self.li(system, out, 0)?,
                    };
                    n += 1;
                    at = nodes.get(system, at)?.next;
                }
                let a = rs[0];
                let b = if n >= 2 {
                    rs[1]
                } else {
                    self.li(system, out, 0)?
                };
                let op: &[u8] = match h {
                    b"sub.overflow" => b"sub",
                    b"mul.overflow" | b"mul.wide" => b"mul",
                    _ => b"add",
                };
                let lo = self.register_op(system, out, op, a, b)?;
                let hi = if h == b"mul.wide" {
                    self.register_op(system, out, b"mulhu", a, b)?
                } else {
                    self.register_op(system, out, b"sltu", lo, a)?
                };
                if want != UNKNOWN && self.info(system, want)?.shape == Shape::Tuple {
                    Ok(Value::Pair(lo, hi))
                } else {
                    Ok(Value::Reg(lo))
                }
            }
            b"cap-alloc-aligned" | b"cap-realloc" => {
                let mut at = if first != NO_NODE {
                    nodes.get(system, first)?.next
                } else {
                    NO_NODE
                };
                while at != NO_NODE {
                    self.expression(system, nodes, out, at, UNKNOWN, report)?;
                    at = nodes.get(system, at)?.next;
                }
                let d = self.vreg();
                let r = self.li(system, out, 0)?;
                let mut dk = Key::new();
                rd(d, &mut dk);
                let mut rk = Key::new();
                rd(r, &mut rk);
                self.line(system, out, &[b"addi", dk.get(), rk.get(), b"0"])?;
                Ok(Value::Reg(d))
            }
            b"mem-zero" | b"mem-move" | b"mem-cmp" => {
                let mut rs = [0u32; 3];
                let mut n = 0usize;
                let mut at = first;
                while at != NO_NODE && n < 3 {
                    let v = self.expression(system, nodes, out, at, UNKNOWN, report)?;
                    rs[n] = match v {
                        Value::Reg(r) => r,
                        Value::Pair(a, _) => a,
                        Value::Never => return Ok(Value::Never),
                        _ => self.li(system, out, 0)?,
                    };
                    n += 1;
                    at = nodes.get(system, at)?.next;
                }
                let helper: &[u8] = if h == b"mem-zero" {
                    b"memset"
                } else if h == b"mem-move" {
                    b"memmove"
                } else {
                    b"memcmp"
                };
                let mut args = Key::new();
                args.put(b"[");
                if h == b"mem-zero" && n >= 2 {
                    let z = self.li(system, out, 0)?;
                    let mut k0 = Key::new();
                    rd(rs[0], &mut k0);
                    let mut kz = Key::new();
                    rd(z, &mut kz);
                    let mut k1 = Key::new();
                    rd(rs[1], &mut k1);
                    args.put(b"(int ")
                        .put(k0.get())
                        .put(b") (int ")
                        .put(kz.get())
                        .put(b") (int ")
                        .put(k1.get())
                        .put(b")");
                } else {
                    let mut i = 0;
                    while i < n {
                        if i > 0 {
                            args.put(b" ");
                        }
                        let mut ki = Key::new();
                        rd(rs[i], &mut ki);
                        args.put(b"(int ").put(ki.get()).put(b")");
                        i += 1;
                    }
                }
                args.put(b"]");
                let d = self.vreg();
                let mut dk = Key::new();
                rd(d, &mut dk);
                let mut res = Key::new();
                res.put(b"(int ").put(dk.get()).put(b")");
                self.line(system, out, &[b"call", helper, args.get(), res.get()])?;
                if h == b"mem-cmp" {
                    Ok(Value::Reg(d))
                } else {
                    Ok(Value::Unit)
                }
            }
            b"borrow-rref" | b"forward" => {
                if first == NO_NODE {
                    return Ok(Value::Unit);
                }
                self.borrow(system, nodes, out, first, true, report)
            }
            b"fn-ref" => {
                if first != NO_NODE {
                    let fn_node = nodes.get(system, first)?;
                    let mut w = [0u8; NAME_BYTES];
                    let wl = text(system, nodes, &fn_node, &mut w)?;
                    let r = self.named_address(system, out, b"function", &w[..wl])?;
                    return Ok(Value::Reg(r));
                }
                Ok(Value::Reg(self.li(system, out, 0)?))
            }
            b"drop" | b"drop-in-place" | b"defer" | b"scope-exit" | b"vec-store" => {
                let mut at = first;
                while at != NO_NODE {
                    self.expression(system, nodes, out, at, UNKNOWN, report)?;
                    at = nodes.get(system, at)?.next;
                }
                Ok(Value::Unit)
            }
            _ => {
                let mut at = first;
                let mut last = Value::Unit;
                while at != NO_NODE {
                    let an = nodes.get(system, at)?;
                    let mut kw = [0u8; NAME_BYTES];
                    let is_kw = an.kind == Kind::Symbol
                        && text(system, nodes, &an, &mut kw)? > 1
                        && kw[0] == b':';
                    if !is_kw && an.kind != Kind::List
                        || (an.kind == Kind::List
                            && !crate::shape::shape::is_map(&an)
                            && !crate::shape::shape::is_vector(&an))
                    {
                        let v = self.expression(system, nodes, out, at, want, report)?;
                        if v == Value::Never {
                            return Ok(Value::Never);
                        }
                        if v != Value::Unit {
                            last = v;
                        }
                    }
                    at = an.next;
                }
                if last == Value::Unit
                    && want != UNKNOWN
                    && want != crate::types::types::UNIT
                    && want != crate::types::types::NEVER
                {
                    let r = self.li(system, out, 0)?;
                    return Ok(Value::Reg(r));
                }
                Ok(last)
            }
        }
    }

    fn extended_precision_float(
        &mut self,
        system: &mut System,
        out: &mut Output,
        h: &[u8],
        ty: Ty,
        vals: &[Value],
    ) -> Result<Value, Error> {
        if ty == F16 && self.has_extension(b"zfh") {
            let hw_bin: Option<&[u8]> = match h {
                b"fadd" => Some(b"fadd.h"),
                b"fsub" => Some(b"fsub.h"),
                b"fmul" => Some(b"fmul.h"),
                b"fdiv" => Some(b"fdiv.h"),
                b"fmin" => Some(b"fmin.h"),
                b"fmax" => Some(b"fmax.h"),
                _ => None,
            };
            if let Some(op) = hw_bin
                && vals.len() >= 2
                && let (Value::Reg(a), Value::Reg(b)) = (vals[0], vals[1])
            {
                let d = self.vreg();
                self.line(system, out, &[b"fmv.h.x", b"ft0", reg(a).get()])?;
                self.line(system, out, &[b"fmv.h.x", b"ft1", reg(b).get()])?;
                if h == b"fmin" || h == b"fmax" {
                    self.line(system, out, &[op, b"ft0", b"ft0", b"ft1"])?;
                } else {
                    self.line(system, out, &[op, b"ft0", b"ft0", b"ft1", b"0"])?;
                }
                self.line(system, out, &[b"fmv.x.h", reg(d).get(), b"ft0"])?;
                return Ok(Value::Reg(d));
            }
        }
        let helper: &[u8] = match (ty, h) {
            (F16, b"fadd") => b"__addhf3",
            (F16, b"fsub") => b"__subhf3",
            (F16, b"fmul") => b"__mulhf3",
            (F16, b"fdiv") => b"__divhf3",
            (F16, b"fma") => b"__fmahf4",
            (F16, b"fmin") => b"__fminhf3",
            (F16, b"fmax") => b"__fmaxhf3",
            (F16, b"fsqrt") => b"__sqrthf2",
            (F16, b"frem") => b"__fmodhf3",
            (BF16, b"fadd") => b"__addbf3",
            (BF16, b"fsub") => b"__subbf3",
            (BF16, b"fmul") => b"__mulbf3",
            (BF16, b"fdiv") => b"__divbf3",
            (BF16, b"fma") => b"__fmabf4",
            (BF16, b"fmin") => b"__fminbf3",
            (BF16, b"fmax") => b"__fmaxbf3",
            (BF16, b"fsqrt") => b"__sqrtbf2",
            (BF16, b"frem") => b"__fmodbf3",
            (F128, b"fadd") => b"__addtf3",
            (F128, b"fsub") => b"__subtf3",
            (F128, b"fmul") => b"__multf3",
            (F128, b"fdiv") => b"__divtf3",
            (F128, b"fma") => b"__fmatf4",
            (F128, b"fmin") => b"__fmintf3",
            (F128, b"fmax") => b"__fmaxtf3",
            (F128, b"fsqrt") => b"__sqrttf2",
            (F128, b"frem") => b"__fmodtf3",
            (F128, b"fneg") => b"__negtf2",
            (F128, b"fabs") => b"__abstf2",
            (F16, b"fneg") | (BF16, b"fneg") => {
                if let Value::Reg(a) = vals[0] {
                    let sign = self.li(system, out, 0x8000)?;
                    let r = self.register_op(system, out, b"xor", a, sign)?;
                    return Ok(Value::Reg(r));
                }
                return Ok(vals[0]);
            }
            (F16, b"fabs") | (BF16, b"fabs") => {
                if let Value::Reg(a) = vals[0] {
                    let mask = self.li(system, out, 0x7fff)?;
                    let r = self.register_op(system, out, b"and", a, mask)?;
                    return Ok(Value::Reg(r));
                }
                return Ok(vals[0]);
            }
            _ => b"__addtf3",
        };
        let res = self.result_value_for(system, out, ty)?;
        self.helper_call(system, out, helper, vals, res)?;
        Ok(res)
    }

    fn float_sign_op(
        &mut self,
        system: &mut System,
        out: &mut Output,
        v: Value,
        is_f64: bool,
        negate: bool,
    ) -> Result<Value, Error> {
        let sign_bit: i128 = if is_f64 && self.xlen == 8 {
            1i128 << 63
        } else {
            1i128 << 31
        };
        match v {
            Value::Reg(r) => {
                if negate {
                    let m = self.li(system, out, sign_bit)?;
                    Ok(Value::Reg(self.register_op(system, out, b"xor", r, m)?))
                } else {
                    let m = self.li(system, out, !sign_bit)?;
                    Ok(Value::Reg(self.register_op(system, out, b"and", r, m)?))
                }
            }
            Value::Pair(lo, hi) => {
                let hi_sign: i128 = 1i128 << 31;
                let new_hi = if negate {
                    let m = self.li(system, out, hi_sign)?;
                    self.register_op(system, out, b"xor", hi, m)?
                } else {
                    let m = self.li(system, out, 0x7fff_ffff)?;
                    self.register_op(system, out, b"and", hi, m)?
                };
                Ok(Value::Pair(lo, new_hi))
            }
            other => Ok(other),
        }
    }

    fn result_value_for(
        &mut self,
        system: &mut System,
        out: &mut Output,
        ty: Ty,
    ) -> Result<Value, Error> {
        if ty == UNKNOWN {
            return Ok(Value::Reg(self.vreg()));
        }
        let class = self.class(system, ty)?;
        if class == b"pair" {
            Ok(Value::Pair(self.vreg(), self.vreg()))
        } else if class == b"cap" {
            Ok(Value::Reg(self.cap_vreg()))
        } else if class == b"memory" {
            let info = self.info(system, ty)?;
            Ok(Value::Addr(
                self.temporary(system, out, info.size, info.align)?,
            ))
        } else {
            Ok(Value::Reg(self.vreg()))
        }
    }

    fn rtti_symbol_for_pointee(
        &mut self,
        system: &mut System,
        ty: Ty,
    ) -> Result<Option<([u8; NAME_BYTES], usize)>, Error> {
        if ty == UNKNOWN {
            return Ok(None);
        }
        let info = self.info(system, ty)?;
        if info.element != UNKNOWN {
            return self.rtti_symbol_for_type(system, info.element);
        }
        self.rtti_symbol_for_type(system, ty)
    }

    fn rtti_symbol_for_type(
        &mut self,
        system: &mut System,
        ty: Ty,
    ) -> Result<Option<([u8; NAME_BYTES], usize)>, Error> {
        if ty == UNKNOWN || self.rtti_count == 0 {
            return Ok(None);
        }
        let mut tbuf = [0u8; 512];
        let tl = self.check.types.text(system, ty, &mut tbuf)?;
        if let Some(ti) = self.find_rtti(&tbuf[..tl]) {
            let mut out = [0u8; NAME_BYTES];
            let n = ti.len().min(NAME_BYTES);
            out[..n].copy_from_slice(&ti[..n]);
            return Ok(Some((out, n)));
        }
        Ok(None)
    }

    fn scale_count(
        &mut self,
        system: &mut System,
        out: &mut Output,
        count_reg: u32,
        elem_size: u64,
    ) -> Result<u32, Error> {
        if elem_size == 1 {
            Ok(count_reg)
        } else if elem_size.is_power_of_two() {
            self.immediate(
                system,
                out,
                b"slli",
                count_reg,
                elem_size.trailing_zeros() as i128,
            )
        } else {
            let s = self.li(system, out, elem_size as i128)?;
            let mut b0 = Binding::new();
            b0.reg = count_reg;
            let mut b1 = Binding::new();
            b1.reg = s;
            match self.internal(system, out, b"mul.wrap", USIZE, &[b0, b1])? {
                Value::Reg(r) => Ok(r),
                _ => Ok(count_reg),
            }
        }
    }

    fn select_value(
        &mut self,
        system: &mut System,
        out: &mut Output,
        cond: u32,
        a: Value,
        b: Value,
    ) -> Result<Value, Error> {
        let else_lbl = self.label();
        let end_lbl = self.label();
        let mut ek = Key::new();
        self.label_text(else_lbl, &mut ek);
        match (a, b) {
            (Value::Reg(ra), Value::Reg(rb)) => {
                let d = self.vreg();
                self.line(system, out, &[b"beq", reg(cond).get(), b"zero", ek.get()])?;
                self.line(system, out, &[b"addi", reg(d).get(), reg(ra).get(), b"0"])?;
                self.jump(system, out, end_lbl)?;
                self.put_label(system, out, else_lbl)?;
                self.line(system, out, &[b"addi", reg(d).get(), reg(rb).get(), b"0"])?;
                self.put_label(system, out, end_lbl)?;
                Ok(Value::Reg(d))
            }
            (Value::Pair(al, ah), Value::Pair(bl, bh)) => {
                let dl = self.vreg();
                let dh = self.vreg();
                self.line(system, out, &[b"beq", reg(cond).get(), b"zero", ek.get()])?;
                self.line(system, out, &[b"addi", reg(dl).get(), reg(al).get(), b"0"])?;
                self.line(system, out, &[b"addi", reg(dh).get(), reg(ah).get(), b"0"])?;
                self.jump(system, out, end_lbl)?;
                self.put_label(system, out, else_lbl)?;
                self.line(system, out, &[b"addi", reg(dl).get(), reg(bl).get(), b"0"])?;
                self.line(system, out, &[b"addi", reg(dh).get(), reg(bh).get(), b"0"])?;
                self.put_label(system, out, end_lbl)?;
                Ok(Value::Pair(dl, dh))
            }
            _ => Ok(a),
        }
    }

    pub(super) fn setjmp_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        h: &[u8],
        report: &mut Report,
    ) -> Result<Value, Error> {
        let node = nodes.get(system, index)?;
        let env_node = nodes.get(system, node.first)?.next;
        if env_node == NO_NODE {
            return Ok(Value::Unit);
        }
        let env_ty = self.type_of(system, nodes, env_node, UNKNOWN, report)?;
        let env = self.expression(system, nodes, out, env_node, env_ty, report)?;
        if env == Value::Never {
            return Ok(Value::Never);
        }
        if h == b"setjmp" {
            let r = self.vreg();
            self.helper_call(system, out, b"setjmp", &[env], Value::Reg(r))?;
            return Ok(Value::Reg(r));
        }
        let val_node = nodes.get(system, env_node)?.next;
        let val = if val_node != NO_NODE {
            let vt = self.type_of(system, nodes, val_node, USIZE, report)?;
            self.expression(system, nodes, out, val_node, vt, report)?
        } else {
            Value::Reg(self.li(system, out, 1)?)
        };
        if val == Value::Never {
            return Ok(Value::Never);
        }
        self.helper_call(system, out, b"longjmp", &[env, val], Value::Unit)?;
        self.trap_jump(system, out, Trap::T07)?;
        Ok(Value::Never)
    }

    fn stack_alloc_bytes(
        &mut self,
        system: &mut System,
        out: &mut Output,
        bytes: u32,
    ) -> Result<Value, Error> {
        let bumped = self.immediate(system, out, b"addi", bytes, 15)?;
        let aligned = self.immediate(system, out, b"andi", bumped, -16)?;
        let neg = self.vreg();
        self.line(
            system,
            out,
            &[b"sub", reg(neg).get(), b"zero", reg(aligned).get()],
        )?;

        if self.check.realisation == Realisation::Cheriot {
            self.line(system, out, &[b"cincaddr", b"sp", b"sp", reg(neg).get()])?;
            let p = self.cap_vreg();
            self.line(system, out, &[b"cmove", reg(p).get(), b"sp"])?;
            let bounded = self.cap_bounds(system, out, p, bytes)?;
            Ok(Value::Reg(bounded))
        } else if self.check.realisation == Realisation::Rvy && self.check.types.purecap {
            self.line(system, out, &[b"yadd", b"sp", b"sp", reg(neg).get()])?;
            let p = self.cap_vreg();
            self.line(system, out, &[b"ymv", reg(p).get(), b"sp"])?;
            let bounded = self.cap_bounds(system, out, p, bytes)?;
            Ok(Value::Reg(bounded))
        } else {
            self.line(system, out, &[b"add", b"sp", b"sp", reg(neg).get()])?;
            let p = self.vreg();
            self.line(system, out, &[b"addi", reg(p).get(), b"sp", b"0"])?;
            if self.soft_pointers() {
                let perms = self
                    .check
                    .capabilities
                    .field(self.check.realisation, &[b"load", b"store"])
                    .unwrap_or(0);
                let pr = self.li(system, out, perms as i128)?;
                let zr = self.li(system, out, 0)?;
                let d = match self.soft_helper(
                    system,
                    out,
                    b"__cap_soft_root",
                    &[
                        Value::Reg(p),
                        Value::Reg(bytes),
                        Value::Reg(pr),
                        Value::Reg(zr),
                    ],
                    false,
                )? {
                    Value::Reg(d) => d,
                    _ => 0,
                };
                Ok(Value::Pair(p, d))
            } else {
                Ok(Value::Reg(p))
            }
        }
    }

    pub(super) fn va_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        op: &[u8],
        report: &mut Report,
    ) -> Result<Value, Error> {
        let node = nodes.get(system, index)?;
        let head = nodes.get(system, node.first)?;
        let first = head.next;
        match op {
            b"va-end" => Ok(Value::Unit),
            b"va-copy" => {
                if first == NO_NODE {
                    return Ok(Value::Unit);
                }
                let src = nodes.get(system, first)?.next;
                if src == NO_NODE {
                    return Ok(Value::Unit);
                }
                let ty = self.type_of(system, nodes, first, UNKNOWN, report)?;
                let v = self.expression(system, nodes, out, src, ty, report)?;
                if let Some(p) = self.place(system, nodes, out, first, report)? {
                    self.store_place(system, out, p, v)?;
                }
                Ok(Value::Unit)
            }
            b"va-start" => {
                if first == NO_NODE {
                    return Ok(Value::Unit);
                }
                if let Some(ap_place) = self.place(system, nodes, out, first, report)? {
                    let r = if self.check.realisation.hardware() && self.check.types.purecap {
                        self.cap_vreg()
                    } else {
                        self.vreg()
                    };
                    let mut k = Key::new();
                    rd(r, &mut k);
                    self.line(system, out, &[b"va-start-ptr", k.get()])?;
                    self.store_place(system, out, ap_place, Value::Reg(r))?;
                }
                Ok(Value::Unit)
            }
            b"va-arg" => {
                if first == NO_NODE {
                    return Ok(Value::Unit);
                }
                let ap_node = nodes.get(system, first)?.next;
                let mut ty = self.parse_type(system, nodes, first)?;
                if ty == UNKNOWN {
                    ty = USIZE;
                }
                let info = self.info(system, ty)?;
                let unit = if info.caps {
                    self.address_width()
                } else {
                    self.xlen
                };
                let step = if info.size <= unit {
                    unit
                } else {
                    info.size.div_ceil(unit) * unit
                };
                if ap_node != NO_NODE
                    && let Some(ap_place) = self.place(system, nodes, out, ap_node, report)?
                {
                    let mut cur = match self.load_place(system, out, ap_place)? {
                        Value::Reg(r) => r,
                        _ => return Ok(Value::Unit),
                    };
                    if self.check.realisation.hardware()
                        && self.check.types.purecap
                        && info.caps
                        && self.check.types.cap > self.xlen
                    {
                        let cap_align = self.check.types.cap;
                        let addr = self.address(system, out, cur)?;
                        let mask = self.li(system, out, (cap_align - 1) as i128)?;
                        let added = self.register_op(system, out, b"add", addr, mask)?;
                        let inv = self.li(system, out, !(cap_align - 1) as i128)?;
                        let aligned = self.register_op(system, out, b"and", added, inv)?;
                        let set_addr: &[u8] = if self.check.realisation == Realisation::Rvy {
                            b"yaddrw"
                        } else {
                            b"csetaddr"
                        };
                        if let Value::Reg(r) =
                            self.emit(system, out, set_addr, true, &[cur, aligned])?
                        {
                            cur = r;
                        }
                    }
                    let val = self.load_place(system, out, Place::new(cur, 0, ty))?;
                    let next_ptr = self.add_offset(system, out, cur, step)?;
                    self.store_place(system, out, ap_place, Value::Reg(next_ptr))?;
                    return Ok(val);
                }
                Ok(Value::Unit)
            }
            _ => Ok(Value::Unit),
        }
    }

    pub(super) fn vla_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        h: &[u8],
        report: &mut Report,
    ) -> Result<Value, Error> {
        let node = nodes.get(system, index)?;
        let first = nodes.get(system, node.first)?.next;
        if h == b"vla-restore" {
            if first == NO_NODE {
                return Ok(Value::Unit);
            }
            let ty = self.type_of(system, nodes, first, USIZE, report)?;
            if ty != UNKNOWN && self.info(system, ty)?.shape == crate::types::info::Shape::Slice {
                return Ok(Value::Unit);
            }
            let saved = match self.expression(system, nodes, out, first, ty, report)? {
                Value::Reg(r) => r,
                Value::Pair(a, _) => a,
                Value::Never => return Ok(Value::Never),
                _ => return Ok(Value::Unit),
            };
            if self.check.realisation == Realisation::Cheriot {
                self.line(system, out, &[b"cmove", b"sp", reg(saved).get()])?;
            } else if self.check.realisation == Realisation::Rvy && self.check.types.purecap {
                self.line(system, out, &[b"ymv", b"sp", reg(saved).get()])?;
            } else {
                self.line(system, out, &[b"addi", b"sp", reg(saved).get(), b"0"])?;
            }
            return Ok(Value::Unit);
        }

        let mut slice_ty = UNKNOWN;
        let (elem_size, count_node) = if h == b"vla-alloc" {
            let ty = self.parse_type(system, nodes, first)?;
            let esize = if ty != UNKNOWN {
                let info = self.info(system, ty)?;
                if info.shape == crate::types::info::Shape::Slice {
                    slice_ty = ty;
                    self.info(system, info.element)?.size.max(1)
                } else {
                    info.size.max(1)
                }
            } else {
                1
            };
            (esize, nodes.get(system, first)?.next)
        } else {
            let next = nodes.get(system, first)?.next;
            if next != NO_NODE {
                (1u64, next)
            } else {
                (1u64, first)
            }
        };
        if count_node == NO_NODE {
            return Ok(Value::Unit);
        }
        let count_reg = match self.expression(system, nodes, out, count_node, USIZE, report)? {
            Value::Reg(r) => r,
            Value::Never => return Ok(Value::Never),
            _ => return Ok(Value::Unit),
        };
        let bytes = self.scale_count(system, out, count_reg, elem_size)?;

        let mut inner_info_pair: Option<(Ty, u32, u64)> = None;
        if slice_ty != UNKNOWN {
            let sinfo = self.info(system, slice_ty)?;
            let einfo = self.info(system, sinfo.element)?;
            if einfo.shape == crate::types::info::Shape::Slice {
                let fnode = nodes.get(system, first)?;
                if fnode.kind == Kind::List && fnode.first != NO_NODE {
                    let elem_node = nodes.get(system, fnode.first)?.next;
                    if elem_node != NO_NODE {
                        let enode = nodes.get(system, elem_node)?;
                        if enode.kind == Kind::List && enode.first != NO_NODE {
                            let eh = nodes.get(system, enode.first)?;
                            if nodes.is(system, &eh, b"vla")? && eh.next != NO_NODE {
                                let inner_cnt_node = nodes.get(system, eh.next)?.next;
                                if inner_cnt_node != NO_NODE {
                                    let inner_cnt_ty =
                                        self.type_of(system, nodes, inner_cnt_node, USIZE, report)?;
                                    let inner_cnt_reg = match self.expression(
                                        system,
                                        nodes,
                                        out,
                                        inner_cnt_node,
                                        inner_cnt_ty,
                                        report,
                                    )? {
                                        Value::Reg(r) => r,
                                        Value::Never => return Ok(Value::Never),
                                        _ => return Ok(Value::Unit),
                                    };
                                    let inner_esize = self.info(system, einfo.element)?.size.max(1);
                                    inner_info_pair =
                                        Some((sinfo.element, inner_cnt_reg, inner_esize));
                                }
                            }
                        }
                    }
                }
            }
        }

        let ptr_val = if let Some((inner_slice_ty, inner_cnt_reg, inner_esize)) = inner_info_pair {
            let row_bytes = self.scale_count(system, out, inner_cnt_reg, inner_esize)?;
            let mut b0 = Binding::new();
            b0.reg = count_reg;
            let mut b1 = Binding::new();
            b1.reg = row_bytes;
            let total_data = match self.internal(system, out, b"mul.wrap", USIZE, &[b0, b1])? {
                Value::Reg(r) => r,
                _ => row_bytes,
            };
            let data_ptr = self.stack_alloc_bytes(system, out, total_data)?;
            let desc_ptr = self.stack_alloc_bytes(system, out, bytes)?;

            let desc_base = match desc_ptr {
                Value::Reg(r) | Value::Pair(r, _) => self.pointer_copy(system, out, r)?,
                _ => 0,
            };
            let (row_base, data_desc) = match data_ptr {
                Value::Pair(r, d) => (self.pointer_copy(system, out, r)?, d),
                Value::Reg(r) => (self.pointer_copy(system, out, r)?, super::NO_DESCRIPTOR),
                _ => (0, super::NO_DESCRIPTOR),
            };
            let rem = self.immediate(system, out, b"addi", count_reg, 0)?;
            let top = self.label();
            let done = self.label();
            let mut dk = Key::new();
            self.label_text(done, &mut dk);
            self.line(system, out, &[b"beq", reg(rem).get(), b"zero", dk.get()])?;
            self.put_label(system, out, top)?;

            let inner_info = self.info(system, inner_slice_ty)?;
            let inner_ptr_ty = self.check.types.pointer_to(system, inner_info.element)?;
            let inner_len_off = if self.check.types.capabilities {
                self.check.types.cap
            } else {
                self.xlen
            };
            let row_val = if data_desc != super::NO_DESCRIPTOR {
                Value::Pair(row_base, data_desc)
            } else if row_base >= super::CAP_BASE {
                Value::Reg(self.cap_bounds(system, out, row_base, row_bytes)?)
            } else {
                Value::Reg(row_base)
            };
            self.store_place(system, out, Place::new(desc_base, 0, inner_ptr_ty), row_val)?;
            self.raw_store(
                system,
                out,
                self.xlen,
                inner_cnt_reg,
                desc_base,
                inner_len_off,
            )?;

            if self.check.realisation == Realisation::Cheriot {
                self.line(
                    system,
                    out,
                    &[
                        b"cincaddr",
                        reg(row_base).get(),
                        reg(row_base).get(),
                        reg(row_bytes).get(),
                    ],
                )?;
            } else if self.check.realisation == Realisation::Rvy && self.check.types.purecap {
                self.line(
                    system,
                    out,
                    &[
                        b"yadd",
                        reg(row_base).get(),
                        reg(row_base).get(),
                        reg(row_bytes).get(),
                    ],
                )?;
            } else {
                self.line(
                    system,
                    out,
                    &[
                        b"add",
                        reg(row_base).get(),
                        reg(row_base).get(),
                        reg(row_bytes).get(),
                    ],
                )?;
            }
            let step = self.pointer_step(desc_base);
            let mut ek = Key::new();
            ek.number(elem_size as u128, false);
            self.line(
                system,
                out,
                &[step, reg(desc_base).get(), reg(desc_base).get(), ek.get()],
            )?;
            self.line(
                system,
                out,
                &[b"addi", reg(rem).get(), reg(rem).get(), b"-1"],
            )?;
            let mut tk = Key::new();
            self.label_text(top, &mut tk);
            self.line(system, out, &[b"bne", reg(rem).get(), b"zero", tk.get()])?;
            self.put_label(system, out, done)?;
            desc_ptr
        } else {
            self.stack_alloc_bytes(system, out, bytes)?
        };
        if slice_ty != UNKNOWN {
            let sinfo = self.info(system, slice_ty)?;
            let cap = if self.check.types.capabilities {
                self.check.types.cap
            } else {
                self.xlen
            };
            let t = self.temporary(system, out, sinfo.size, sinfo.align)?;
            let pointer = self.check.types.pointer_to(system, sinfo.element)?;
            self.store_place(system, out, Place::new(t, 0, pointer), ptr_val)?;
            self.raw_store(system, out, self.xlen, count_reg, t, cap)?;
            return Ok(Value::Addr(t));
        }
        Ok(ptr_val)
    }
}

fn reg(n: u32) -> Key {
    let mut k = Key::new();
    rd(n, &mut k);
    k
}

fn value_binding(v: Value) -> Binding {
    let mut b = Binding::new();
    match v {
        Value::Reg(r) => b.reg = r,
        Value::Pair(lo, hi) => {
            b.reg = lo;
            b.reg_hi = hi;
        }
        _ => {}
    }
    b
}
