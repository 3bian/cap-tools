// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::emit::trap::Trap;
use crate::report::Report;
use crate::types::info::{INTEGER as LITERAL, Shape, Ty, UNKNOWN};
use crate::types::key::Key;
use crate::types::types::{BOOL, NEVER, UNIT};

use super::{Lower, Value, arg_text, is_cast, linker, rd};

impl Lower {
    pub(super) fn extend_from(
        &mut self,
        system: &mut System,
        out: &mut Output,
        v: u32,
        bits: u32,
        signed: bool,
    ) -> Result<u32, Error> {
        if bits >= 32 {
            return Ok(v);
        }
        let up = self.immediate(system, out, b"slli", v, (32 - bits) as i128)?;
        self.immediate(
            system,
            out,
            if signed { b"srai" } else { b"srli" },
            up,
            (32 - bits) as i128,
        )
    }

    pub(crate) fn helper_call(
        &mut self,
        system: &mut System,
        out: &mut Output,
        name: &[u8],
        args: &[Value],
        result: Value,
    ) -> Result<(), Error> {
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"call")?;
        self.emitter.atom(system, out, linker(name))?;
        self.emitter.open_vector(system, out)?;
        let mut k = 0;
        while k < args.len() {
            let mut a = Key::new();
            arg_text(args[k], &mut a);
            self.emitter.wrap(system, out, a.get())?;
            k += 1;
        }
        self.emitter.close(system, out)?;
        let mut r = Key::new();
        if result == Value::Unit {
            r.put(b"[]");
        } else {
            arg_text(result, &mut r);
        }
        self.emitter.wrap(system, out, r.get())?;
        self.emitter.close(system, out)
    }

    pub(super) fn quad(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        if ty == UNKNOWN || ty == UNIT || ty == NEVER || ty == LITERAL {
            return Ok(false);
        }
        let info = self.info(system, ty)?;
        Ok(!info.caps && Lower::scalar(&info) && info.size > 2 * self.xlen)
    }

    pub(super) fn quad_cast(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        kind: &[u8],
        source: Ty,
        result: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let node = nodes.get(system, index)?;
        let head = nodes.get(system, node.first)?;
        let e = nodes.get(system, head.next)?.next;
        let v = self.expression(system, nodes, out, e, source, report)?;
        if v == Value::Never {
            return Ok(Value::Never);
        }
        let s = self.info(system, source)?;
        let r = self.info(system, result)?;
        let s_signed = s.shape == Shape::Signed;
        let r_signed = r.shape == Shape::Signed;
        let float_source = s.shape == Shape::Float;
        let float_result = r.shape == Shape::Float;
        let trapping = kind == b"trap";
        if float_source && !float_result && (trapping || kind.is_empty()) {
            let mut name = Key::new();
            name.put(b"__cap_f2i_")
                .put(if trapping { b"trap" } else { b"sat" })
                .put(if s.bits == 64 { b"_df" } else { b"_sf" })
                .put(if r_signed { b"_i128" } else { b"_u128" });
            let dst = self.temporary(system, out, 16, 8)?;
            let args = [Value::Reg(dst), v];
            if trapping {
                let code = self.vreg();
                self.helper_call(system, out, name.get(), &args, Value::Reg(code))?;
                self.trap_if(system, out, code, Trap::T05)?;
            } else {
                self.helper_call(system, out, name.get(), &args, Value::Unit)?;
            }
            return Ok(Value::Addr(dst));
        }
        if float_result && !float_source && kind.is_empty() {
            let a = match v {
                Value::Addr(a) => a,
                _ => return Ok(Value::Unit),
            };
            let mut name = Key::new();
            name.put(b"__cap_i2f")
                .put(if s_signed { b"_i128" } else { b"_u128" })
                .put(if r.bits == 64 { b"_df" } else { b"_sf" });
            let d = if r.bits == 64 {
                let l = self.vreg();
                let h = self.vreg();
                Value::Pair(l, h)
            } else {
                Value::Reg(self.vreg())
            };
            self.helper_call(system, out, name.get(), &[Value::Reg(a)], d)?;
            return Ok(d);
        }
        if float_source || float_result {
            return Ok(Value::Unit);
        }
        let s_quad = self.quad(system, source)?;
        let r_quad = self.quad(system, result)?;
        if r_quad {
            if let Value::Addr(a) = v {
                let mut w = [0u32; 4];
                let mut i = 0;
                while i < 4 {
                    w[i] = self.raw_load(system, out, 4, a, i as u64 * 4)?;
                    i += 1;
                }
                if trapping && s_signed != r_signed {
                    self.trap_branch(system, out, b"blt", w[3], 0, Trap::T05)?;
                }
                if kind == b"sat" && s_signed != r_signed {
                    let m = self.immediate(system, out, b"srai", w[3], 31)?;
                    let keep = self.immediate(system, out, b"xori", m, -1)?;
                    let mut i = 0;
                    while i < 4 {
                        let kept = self.register_op(system, out, b"and", w[i], keep)?;
                        w[i] = if s_signed {
                            kept
                        } else {
                            let fill = if i == 3 {
                                self.immediate(system, out, b"srli", m, 1)?
                            } else {
                                m
                            };
                            self.register_op(system, out, b"or", kept, fill)?
                        };
                        i += 1;
                    }
                }
                return self.quad_words(system, out, w);
            }
            let (lo, hi) = match v {
                Value::Reg(x) => (x, 0u32),
                Value::Pair(l, h) => (l, h),
                _ => return Ok(Value::Unit),
            };
            let sign_extend = s_signed;
            let lo = if hi == 0 {
                self.extend_from(system, out, lo, s.bits, sign_extend)?
            } else {
                lo
            };
            let hi = if hi != 0 {
                hi
            } else if sign_extend {
                self.immediate(system, out, b"srai", lo, 31)?
            } else {
                self.li(system, out, 0)?
            };
            let fill = if sign_extend {
                self.immediate(system, out, b"srai", hi, 31)?
            } else {
                self.li(system, out, 0)?
            };
            let mut w = [lo, hi, fill, fill];
            if trapping && s_signed && !r_signed {
                self.trap_branch(system, out, b"blt", fill, 0, Trap::T05)?;
            }
            if kind == b"sat" && s_signed && !r_signed {
                let keep = self.immediate(system, out, b"xori", fill, -1)?;
                let mut i = 0;
                while i < 4 {
                    w[i] = self.register_op(system, out, b"and", w[i], keep)?;
                    i += 1;
                }
            }
            return self.quad_words(system, out, w);
        }
        if !s_quad {
            return Ok(Value::Unit);
        }
        let mut a = match v {
            Value::Addr(a) => a,
            _ => return Ok(Value::Unit),
        };
        if kind == b"sat" || trapping {
            let (rmin, rmax) = self.range(system, result)?;
            let t = self.temporary(system, out, 16, 8)?;
            self.copy(system, out, t, a, 16, 8)?;
            let mut name = Key::new();
            Lower::quad_name(b"cmp", s_signed, &mut name);
            let mut k = 0;
            while k < 2 {
                let upper = k == 0;
                if !upper && !s_signed {
                    k += 1;
                    continue;
                }
                let bound = if upper { rmax } else { rmin };
                let b = match self.literal(system, out, bound, source)? {
                    Value::Addr(b) => b,
                    _ => return Ok(Value::Unit),
                };
                let c = self.vreg();
                self.helper_call(
                    system,
                    out,
                    name.get(),
                    &[Value::Reg(a), Value::Reg(b)],
                    Value::Reg(c),
                )?;
                let skip = self.label();
                let mut ck = Key::new();
                rd(c, &mut ck);
                let mut l = Key::new();
                self.label_text(skip, &mut l);
                if upper {
                    self.line(system, out, &[b"bge", b"zero", ck.get(), l.get()])?;
                } else {
                    self.line(system, out, &[b"bge", ck.get(), b"zero", l.get()])?;
                }
                if trapping {
                    let mut tl = Key::new();
                    self.trap_label(Trap::T05, &mut tl);
                    self.traps |= 1 << (Trap::T05.number() - 1);
                    self.line(system, out, &[b"jal", b"zero", tl.get()])?;
                } else {
                    self.copy(system, out, t, b, 16, 8)?;
                }
                self.put_label(system, out, skip)?;
                k += 1;
            }
            if !trapping {
                a = t;
            }
        } else if !kind.is_empty() && kind != b"bits" {
            return Ok(Value::Unit);
        }
        let w0 = self.raw_load(system, out, 4, a, 0)?;
        if r.bits == 64 {
            let w1 = self.raw_load(system, out, 4, a, 4)?;
            return Ok(Value::Pair(w0, w1));
        }
        let bits = if r.shape == Shape::Bool { 8 } else { r.bits };
        let x = self.extend_from(system, out, w0, bits, r_signed)?;
        Ok(Value::Reg(x))
    }

    pub(super) fn quad_name(op: &[u8], signed: bool, out: &mut Key) {
        out.put(b"__cap_");
        let mut i = 0;
        while i < op.len() {
            out.put(if op[i] == b'.' { b"_" } else { &op[i..i + 1] });
            i += 1;
        }
        out.put(if signed { b"_i128" } else { b"_u128" });
    }

    pub(super) fn quad_operation(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        op: &[u8],
        operand: Ty,
        result: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let node = nodes.get(system, index)?;
        let head = nodes.get(system, node.first)?;
        if is_cast(op) {
            let kind = if op == b"cast" {
                b"" as &[u8]
            } else {
                &op[5..]
            };
            return self.quad_cast(system, nodes, out, index, kind, operand, result, report);
        }
        let signed = self.info(system, operand)?.shape == Shape::Signed;
        let base_end = {
            let mut i = 0;
            while i < op.len() && op[i] != b'.' {
                i += 1;
            }
            i
        };
        let base = &op[..base_end];
        let shift = base == b"shl" || base == b"shr" || base == b"sar";
        let trapping = op.len() > 5 && &op[op.len() - 5..] == b".trap";
        let mut values = [Value::Unit; 2];
        let mut count = 0;
        let mut at = head.next;
        while at != NO_NODE && count < 2 {
            let next = nodes.get(system, at)?.next;
            let mut want = operand;
            if shift && count == 1 {
                want = self.type_of(system, nodes, at, operand, report)?;
            }
            let v = self.expression(system, nodes, out, at, want, report)?;
            if v == Value::Never {
                return Ok(Value::Never);
            }
            let v = match v {
                Value::Addr(a) if next != NO_NODE => {
                    let t = self.temporary(system, out, 16, 8)?;
                    self.copy(system, out, t, a, 16, 8)?;
                    Value::Addr(t)
                }
                v => v,
            };
            values[count] = v;
            count += 1;
            at = next;
        }
        if shift && count == 2 {
            let amount = values[1];
            let (low, high) = match amount {
                Value::Reg(r) => (r, 0),
                Value::Pair(l, h) => (l, h),
                Value::Addr(a) => {
                    let w0 = self.raw_load(system, out, 4, a, 0)?;
                    let w1 = self.raw_load(system, out, 4, a, 4)?;
                    let w2 = self.raw_load(system, out, 4, a, 8)?;
                    let w3 = self.raw_load(system, out, 4, a, 12)?;
                    let o1 = self.register_op(system, out, b"or", w1, w2)?;
                    let o2 = self.register_op(system, out, b"or", o1, w3)?;
                    (w0, o2)
                }
                _ => return Ok(Value::Unit),
            };
            if high != 0 && trapping {
                let mut hk = Key::new();
                rd(high, &mut hk);
                let mut l = Key::new();
                self.trap_label(Trap::T05, &mut l);
                self.traps |= 1 << (Trap::T05.number() - 1);
                self.line(system, out, &[b"bne", hk.get(), b"zero", l.get()])?;
            }
            values[1] = Value::Reg(low);
        }
        let mut name = Key::new();
        let compare = result == BOOL;
        if compare {
            Lower::quad_name(b"cmp", signed, &mut name);
            let mut args = [values[0], values[1]];
            let mut i = 0;
            while i < 2 {
                if let Value::Addr(a) = args[i] {
                    args[i] = Value::Reg(a);
                }
                i += 1;
            }
            let r = self.vreg();
            self.helper_call(system, out, name.get(), &args, Value::Reg(r))?;
            let d = match op {
                b"eq" => self.immediate(system, out, b"sltiu", r, 1)?,
                b"ne" => {
                    let z = self.vreg();
                    let mut zk = Key::new();
                    rd(z, &mut zk);
                    let mut rk = Key::new();
                    rd(r, &mut rk);
                    self.line(system, out, &[b"sltu", zk.get(), b"zero", rk.get()])?;
                    z
                }
                b"lt" => self.immediate(system, out, b"slti", r, 0)?,
                b"le" => self.immediate(system, out, b"slti", r, 1)?,
                b"gt" => {
                    let z = self.vreg();
                    let mut zk = Key::new();
                    rd(z, &mut zk);
                    let mut rk = Key::new();
                    rd(r, &mut rk);
                    self.line(system, out, &[b"slt", zk.get(), b"zero", rk.get()])?;
                    z
                }
                _ => {
                    let t = self.immediate(system, out, b"slti", r, 0)?;
                    self.immediate(system, out, b"xori", t, 1)?
                }
            };
            return Ok(Value::Reg(d));
        }
        Lower::quad_name(op, signed, &mut name);
        let dst = self.temporary(system, out, 16, 8)?;
        let mut args = [Value::Reg(dst), Value::Unit, Value::Unit];
        let mut n = 1;
        let mut i = 0;
        while i < count {
            args[n] = match values[i] {
                Value::Addr(a) => Value::Reg(a),
                v => v,
            };
            n += 1;
            i += 1;
        }
        let returns_code = trapping || base == b"div" || base == b"rem";
        if returns_code {
            let code = self.vreg();
            self.helper_call(system, out, name.get(), &args[..n], Value::Reg(code))?;
            if trapping && base != b"rem" {
                self.trap_if(system, out, code, Trap::T05)?;
            }
            if base == b"div" || base == b"rem" {
                self.trap_if(system, out, code, Trap::T06)?;
            }
        } else {
            self.helper_call(system, out, name.get(), &args[..n], Value::Unit)?;
        }
        Ok(Value::Addr(dst))
    }

    pub(super) fn quad_words(
        &mut self,
        system: &mut System,
        out: &mut Output,
        words: [u32; 4],
    ) -> Result<Value, Error> {
        let t = self.temporary(system, out, 16, 8)?;
        let mut i = 0;
        while i < 4 {
            self.raw_store(system, out, 4, words[i], t, i as u64 * 4)?;
            i += 1;
        }
        Ok(Value::Addr(t))
    }

    pub(super) fn trap_if(
        &mut self,
        system: &mut System,
        out: &mut Output,
        code: u32,
        trap: Trap,
    ) -> Result<(), Error> {
        let t = self.li(system, out, trap.number() as i128)?;
        let mut ck = Key::new();
        rd(code, &mut ck);
        let mut tk = Key::new();
        rd(t, &mut tk);
        let mut l = Key::new();
        self.trap_label(trap, &mut l);
        self.traps |= 1 << (trap.number() - 1);
        self.line(system, out, &[b"beq", ck.get(), tk.get(), l.get()])
    }
}
