// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::kind::Kind;
use crate::lex::token::NO_NAME;
use crate::parse::parser::Parser;
use crate::parse::specifiers::Specifiers;

use super::state::{GLOBAL, NO_PARAM, NONE, Operand, PARAMS, Reach, Role};
use super::support::Line;

impl Parser {
    pub fn delete_expression(&mut self, system: &mut System) -> Result<(), Error> {
        let m = self.mark();
        self.advance(system)?;
        let is_array = self.is(b"[");
        if is_array {
            self.advance(system)?;
            self.expect(system, b"]")?;
        }
        self.runtime_declarations(system)?;
        let p0 = self.mark();
        self.cast_expression(system)?;
        let o = self.cpp.operand;
        let mut pointer = Line::new();
        let end = self.mark();
        self.cpp_copy(system, p0, end, &mut pointer)?;
        self.out.truncate(m);
        if is_array {
            self.hoisted
                .add(system, b"(declare cxx/_ZdaPv [p (ptr void)] void)\n")?;
            let mut line = Line::new();
            line.put(b"(call cxx/_ZdaPv ");
            line.put(pointer.get());
            line.put(b")");
            return self.cpp_write_line(system, &line);
        }
        let known = o.at == p0 && o.end == end && o.class != NONE && o.reach == Reach::Pointer;
        let mut local = Line::new();
        self.cpp_temporary(b"__cap_delete.", &mut local);
        let mut line = Line::new();
        line.put(b"(begin (local ");
        line.put(local.get());
        line.put(b" (ptr ");
        if known {
            line.put(self.cpp.class_at(o.class).lisp());
        } else {
            line.put(b"void");
        }
        line.put(b") ");
        line.put(pointer.get());
        line.put(b")");
        if known && self.cpp.class_at(o.class).destructor {
            let d = self.cpp.special(o.class, Role::Destructor);
            let mut slots = super::classes::Slots {
                declared: [NONE; 64],
                final_: [NONE; 64],
                owner: [NONE; 64],
                count: 0,
            };
            self.slots(system, o.class, &mut slots);
            let mut virtual_ = d != NONE && self.cpp.member_at(d).virtual_;
            let mut s = 0;
            while s < slots.count {
                let k = slots.declared[s];
                if k == NONE || self.cpp.member_at(k).role == Role::Destructor {
                    virtual_ = true;
                }
                s += 1;
            }
            if virtual_ {
                line.put(b" (call (field (deref ");
                self.vtable_of(&local, o.class, &mut line);
                line.put(b") __deleting) ");
                line.put(local.get());
                line.put(b"))");
                if line.overflow {
                    return Err(self.cpp_long());
                }
                return self.write(system, line.get());
            } else {
                line.put(b" (call ");
                self.destructor_name(o.class, &mut line);
                line.put(b" ");
            }
            line.put(local.get());
            line.put(b")");
        }
        line.put(b" (call cxx/_ZdlPv ");
        line.put(local.get());
        line.put(b"))");
        if line.overflow {
            return Err(self.cpp_long());
        }
        self.write(system, line.get())
    }

    pub fn named_cast(&mut self, system: &mut System) -> Result<(), Error> {
        let m = self.mark();
        self.advance(system)?;
        self.expect(system, b"<")?;
        self.write(system, b"(cast ")?;
        let t0 = self.mark();
        self.type_name(system)?;
        let t1 = self.mark();
        let mut ty = Line::new();
        self.cpp_copy(system, t0, t1, &mut ty)?;
        self.close_angle(system)?;
        self.expect(system, b"(")?;
        self.write(system, b" ")?;
        let e0 = self.mark();
        self.expression(system)?;
        let e1 = self.mark();
        let eo = self.cpp.operand;
        let mut converted_class = false;
        let mut upcast_base = NONE;
        if eo.at == e0
            && eo.end == e1
            && eo.class != NONE
            && (eo.reach == Reach::Value || eo.reach == Reach::Reference)
        {
            let mut tl = super::lisp::Lisp::new();
            let (tc, tr) = match tl.read(ty.get()) {
                Some(tn) => self.cpp_reach(&tl, tn),
                None => (NONE, Reach::Value),
            };
            if ty.get().starts_with(b"(ptr ") {
                let _ = self.cpp_implicit_pointer_conversion(system, eo.class, e0, e1)?;
            } else if tc == NONE && tr != Reach::Pointer {
                if self.cpp_implicit_conversion(system, eo.class, e0, e1)? {
                    converted_class = true;
                }
            } else if !self.cpp.dependent
                && tc != NONE
                && tc == eo.class
                && tr == Reach::Reference
                && ty.get().starts_with(b"(rref ")
            {
                converted_class = true;
            } else if tc != NONE && tc != eo.class && (tr == Reach::Reference || tr == Reach::Value)
            {
                let mut path = [0usize; 8];
                let mut path_len = 0usize;
                if self.find_base_path(eo.class, tc, &mut path, &mut path_len) && path_len > 0 {
                    let mut cur_cls = eo.class;
                    let mut pi = 0usize;
                    let mut end_pos = e1;
                    while pi < path_len {
                        let cl = self.cpp.class_at(cur_cls);
                        let bidx = path[pi];
                        let mut fname = Line::new();
                        fname.put(b" ");
                        super::support::put_base_field_name(&cl, bidx, &mut fname);
                        fname.put(b")");
                        self.out.insert(system, end_pos, fname.get())?;
                        self.out.insert(system, e0, b"(field ")?;
                        end_pos += 7 + fname.length as u64;
                        cur_cls = if cl.base_count > 0 {
                            cl.bases[bidx]
                        } else {
                            cl.base
                        };
                        pi += 1;
                    }
                    converted_class = true;
                    upcast_base = tc;
                } else if tr == Reach::Value {
                    converted_class = self.cpp_class_conversion(system, eo.class, tc, e0, e1)?;
                }
            }
        }
        if !converted_class {
            let mut tl = super::lisp::Lisp::new();
            let (tc, tr) = match tl.read(ty.get()) {
                Some(tn) => self.cpp_reach(&tl, tn),
                None => (NONE, Reach::Value),
            };
            if tc != NONE && tr == Reach::Value && self.cpp.class_at(tc).construct {
                converted_class = self.cpp_construct_from(system, tc, e0, true)?;
            }
        }
        self.expect(system, b")")?;
        if converted_class {
            self.out.remove(system, m, e0)?;
        } else {
            self.write(system, b")")?;
        }
        if upcast_base != NONE {
            self.operand(m, upcast_base, Reach::Reference);
            return Ok(());
        }
        let mut l = super::lisp::Lisp::new();
        if let Some(node) = l.read(ty.get()) {
            let (c, r) = self.cpp_reach(&l, node);
            if c != NONE {
                self.operand(m, c, r);
            }
        }
        Ok(())
    }

    pub fn new_expression(&mut self, system: &mut System) -> Result<(), Error> {
        let m = self.mark();
        self.advance(system)?;
        let mut placement = Line::new();
        if self.is(b"(") {
            self.advance(system)?;
            let mut is_placement = !self.starts_type_ahead(system)?;
            if !is_placement {
                let rec = self.cpp_record(system)?;
                let mut depth = 1u32;
                while self.t.kind != Kind::End && depth > 0 {
                    if self.is(b"(") {
                        depth += 1;
                    } else if self.is(b")") {
                        depth -= 1;
                    }
                    self.advance(system)?;
                }
                is_placement = self.starts_type();
                let r = self.cpp_range(rec);
                self.cpp_replay(system, r.start, r.end, NONE)?;
            }
            if is_placement {
                let p0 = self.mark();
                self.assignment_expression(system)?;
                let p1 = self.mark();
                self.cpp_copy(system, p0, p1, &mut placement)?;
                self.out.truncate(p0);
                self.expect(system, b")")?;
            } else {
                let mut s = Specifiers::new(self.mark());
                self.specifier_qualifier_list(system, &mut s)?;
                self.expect(system, b")")?;
                self.out.truncate(m);
                return Err(self.cpp_not_covered(b"parenthesised `new (T)`"));
            }
        }
        let mut s = Specifiers::new(self.mark());
        self.specifier_qualifier_list(system, &mut s)?;
        if self.is(b"*") {
            return Err(self.cpp_not_covered(b"`new` of pointers"));
        }
        let mut ty = Line::new();
        self.cpp_copy(system, s.type_start, s.end, &mut ty)?;
        if self.is(b"[") {
            self.advance(system)?;
            let c0 = self.mark();
            self.expression(system)?;
            let c1 = self.mark();
            let mut count = Line::new();
            self.cpp_copy(system, c0, c1, &mut count)?;
            self.expect(system, b"]")?;
            self.out.truncate(m);
            if placement.length == 0 {
                self.runtime_declarations(system)?;
            }
            if self.is(b"(") {
                self.advance(system)?;
                self.expect(system, b")")?;
            } else if self.is(b"{") {
                self.advance(system)?;
                self.expect(system, b"}")?;
            }
            let class = self.class_through(ty.get());
            let mut local = Line::new();
            self.cpp_temporary(b"__cap_new.", &mut local);
            let mut line = Line::new();
            line.put(b"(begin (local ");
            line.put(local.get());
            line.put(b" (ptr ");
            line.put(ty.get());
            line.put(b") (cast (ptr ");
            line.put(ty.get());
            line.put(b") ");
            if placement.length > 0 {
                line.put(placement.get());
                line.put(b"))");
            } else {
                line.put(b"(call ");
                line.put(if self.long64 {
                    b"cxx/_Znam"
                } else {
                    b"cxx/_Znaj"
                });
                line.put(b" (mul (sizeof ");
                line.put(ty.get());
                line.put(b") (cast ");
                line.put(if self.long64 {
                    b"unsigned-long"
                } else {
                    b"unsigned"
                });
                line.put(b" ");
                line.put(count.get());
                line.put(b")))))");
            }
            line.put(b" ");
            line.put(local.get());
            line.put(b")");
            if line.overflow || count.overflow || ty.overflow {
                return Err(self.cpp_long());
            }
            self.write(system, line.get())?;
            self.operand(m, class, Reach::Pointer);
            return Ok(());
        }
        self.out.truncate(m);
        if placement.length == 0 {
            self.runtime_declarations(system)?;
        }
        let class = self.class_through(ty.get());
        let mut local = Line::new();
        self.cpp_temporary(b"__cap_new.", &mut local);
        let mut line = Line::new();
        line.put(b"(begin (local ");
        line.put(local.get());
        line.put(b" (ptr ");
        line.put(ty.get());
        line.put(b") (cast (ptr ");
        line.put(ty.get());
        line.put(b") ");
        if placement.length > 0 {
            line.put(placement.get());
            line.put(b"))");
        } else {
            line.put(b"(call ");
            line.put(if self.long64 {
                b"cxx/_Znwm"
            } else {
                b"cxx/_Znwj"
            });
            line.put(b" (sizeof ");
            line.put(ty.get());
            line.put(b"))))");
        }
        self.write(system, line.get())?;
        let parenthesised = self.is(b"(");
        if parenthesised {
            self.advance(system)?;
        }
        let ctor_k = if class != NONE {
            self.cpp_constructor(class)
        } else {
            NONE
        };
        let mut implicit_copy_new = false;
        let mut pre_parsed_arg = false;
        let mut copy_arg = Line::new();
        if class != NONE && parenthesised && !self.is(b")") {
            let mut has_copy_ctor = false;
            let mut single_or_no_ctor = ctor_k == NONE;
            if ctor_k != NONE {
                let ovs = self.cpp.overloads(ctor_k);
                single_or_no_ctor = ovs.count <= 1;
                let mut oi = 0usize;
                while oi < ovs.count {
                    let o = ovs.found[oi];
                    if self.cpp_is_copy_constructor(o) || self.cpp_is_move_constructor(o) {
                        has_copy_ctor = true;
                        break;
                    }
                    oi += 1;
                }
            }
            if !has_copy_ctor
                && single_or_no_ctor
                && (self.cpp.class_at(class).construct || ctor_k != NONE)
            {
                let a0 = self.mark();
                self.assignment_expression(system)?;
                let a1 = self.mark();
                let is_single_same_class = if self.is(b")") {
                    if self.cpp.operand.class == class && self.cpp.operand.at == a0 {
                        true
                    } else {
                        let mut arg_ty = Line::new();
                        if self
                            .cpp_expression_type(system, a0, false, &mut arg_ty)
                            .is_ok()
                            && !arg_ty.overflow
                        {
                            let mut raw_t = arg_ty.get();
                            loop {
                                if raw_t.starts_with(b"(lease read ") && raw_t.ends_with(b")") {
                                    raw_t = &raw_t[12..raw_t.len() - 1];
                                } else if raw_t.starts_with(b"(lease write ")
                                    && raw_t.ends_with(b")")
                                {
                                    raw_t = &raw_t[13..raw_t.len() - 1];
                                } else if raw_t.starts_with(b"(rref ") && raw_t.ends_with(b")") {
                                    raw_t = &raw_t[6..raw_t.len() - 1];
                                } else if raw_t.starts_with(b"(const ") && raw_t.ends_with(b")") {
                                    raw_t = &raw_t[7..raw_t.len() - 1];
                                } else {
                                    break;
                                }
                            }
                            self.cpp.class(raw_t) == class
                        } else {
                            false
                        }
                    }
                } else {
                    false
                };
                self.cpp_copy(system, a0, a1, &mut copy_arg)?;
                self.out.truncate(a0);
                if is_single_same_class {
                    self.expect(system, b")")?;
                    implicit_copy_new = true;
                } else {
                    pre_parsed_arg = true;
                }
            }
        }
        if implicit_copy_new {
            let mut needs_memberwise = false;
            if self.cpp.class_at(class).base == NONE {
                let mut mi = 0usize;
                while mi < self.cpp.member_count {
                    let fm = self.cpp.member_at(mi);
                    if fm.class == class
                        && fm.role == Role::Field
                        && fm.field_class != NONE
                        && self.user_copy(fm.field_class, false) != NONE
                    {
                        needs_memberwise = true;
                        break;
                    }
                    mi += 1;
                }
            }
            if needs_memberwise {
                let mut src_local = Line::new();
                self.cpp_temporary(b"__cap_src.", &mut src_local);
                line.clear();
                line.put(b" (local ");
                line.put(src_local.get());
                line.put(b" (ptr ");
                line.put(ty.get());
                line.put(b") (addr-of ");
                line.put(copy_arg.get());
                line.put(b"))");
                self.write(system, line.get())?;
                let mut mi = 0usize;
                while mi < self.cpp.member_count {
                    let fm = self.cpp.member_at(mi);
                    if fm.class == class && fm.role == Role::Field {
                        let fk = if fm.field_class != NONE {
                            self.user_copy(fm.field_class, false)
                        } else {
                            NONE
                        };
                        line.clear();
                        if fk != NONE {
                            self.cpp.mark_member_used(fk);
                            let fkm = self.cpp.member_at(fk);
                            line.put(b" (call ");
                            line.put(fkm.mangled());
                            line.put(b" (addr-of (field (deref ");
                            line.put(local.get());
                            line.put(b") ");
                            line.put(fm.name());
                            line.put(b")) (borrow (field (deref ");
                            line.put(src_local.get());
                            line.put(b") ");
                            line.put(fm.name());
                            line.put(b")))");
                        } else {
                            line.put(b" (set! (field (deref ");
                            line.put(local.get());
                            line.put(b") ");
                            line.put(fm.name());
                            line.put(b") (field (deref ");
                            line.put(src_local.get());
                            line.put(b") ");
                            line.put(fm.name());
                            line.put(b"))");
                        }
                        self.write(system, line.get())?;
                    }
                    mi += 1;
                }
            } else {
                line.clear();
                line.put(b" (set! (deref ");
                line.put(local.get());
                line.put(b") ");
                line.put(copy_arg.get());
                line.put(b")");
                self.write(system, line.get())?;
            }
        } else if class != NONE && (self.cpp.class_at(class).construct || ctor_k != NONE) {
            let k = ctor_k;
            let (refs, reads, classes) = if k == NONE {
                (0, 0, [NO_PARAM; PARAMS])
            } else {
                let c = self.cpp.member_at(k);
                (c.references, c.reads, c.classes)
            };
            line.clear();
            line.put(b" (call ");
            let at = self.mark() + line.length as u64;
            self.constructor_name(system, class, &mut line)?;
            let callee = (at, self.mark() + line.length as u64);
            line.put(b" ");
            line.put(local.get());
            self.write(system, line.get())?;
            self.cpp.argument_count = 0;
            self.cpp.argument_types.clear();
            if pre_parsed_arg {
                self.write(system, b" ")?;
                if refs & 1 != 0 {
                    self.write(
                        system,
                        if reads & 1 != 0 {
                            b"(borrow "
                        } else {
                            b"(borrow-mut "
                        },
                    )?;
                    self.write(system, copy_arg.get())?;
                    self.write(system, b")")?;
                } else {
                    self.write(system, copy_arg.get())?;
                }
                let mut arg_i = 1usize;
                while self.is(b",") {
                    self.advance(system)?;
                    self.write(system, b" ")?;
                    let is_ref = arg_i < 32 && refs & (1u32 << arg_i) != 0;
                    if is_ref {
                        let is_read = reads & (1u32 << arg_i) != 0;
                        self.write(
                            system,
                            if is_read {
                                b"(borrow "
                            } else {
                                b"(borrow-mut "
                            },
                        )?;
                        self.assignment_expression(system)?;
                        self.write(system, b")")?;
                    } else {
                        self.assignment_expression(system)?;
                    }
                    arg_i += 1;
                }
                self.expect(system, b")")?;
            } else if parenthesised {
                self.cpp.noting_arguments = k != NONE && self.cpp.overloads(k).count > 1;
                self.call_arguments(system, refs, reads, &classes)?;
            }
            self.cpp_name_chosen(system, k, callee)?;
            self.write(system, b")")?;
        } else if parenthesised {
            if !self.is(b")") {
                line.clear();
                line.put(b" (set! (deref ");
                line.put(local.get());
                line.put(b") ");
                self.write(system, line.get())?;
                self.assignment_expression(system)?;
                self.write(system, b")")?;
            } else {
                line.clear();
                line.put(b" (set! (deref ");
                line.put(local.get());
                line.put(b") (zero-init ");
                line.put(ty.get());
                line.put(b"))");
                self.write(system, line.get())?;
            }
            self.expect(system, b")")?;
        }
        line.clear();
        line.put(b" ");
        line.put(local.get());
        line.put(b")");
        self.write(system, line.get())?;
        self.operand(m, class, Reach::Pointer);
        Ok(())
    }

    pub fn standard_expression(&mut self, system: &mut System) -> Result<(), Error> {
        let m = self.mark();
        self.advance(system)?;
        self.expect(system, b":")?;
        self.expect(system, b":")?;
        if self.cpp_is(b"template") {
            self.advance(system)?;
        }
        let (w, n) = self.cpp_word();
        match &w[..n] {
            b"move" => {
                self.advance(system)?;
                self.expect(system, b"(")?;
                self.write(system, b"(move ")?;
                let inner = self.mark();
                self.assignment_expression(system)?;
                let o = self.cpp.operand;
                self.expect(system, b")")?;
                self.write(system, b")")?;
                if o.at == inner
                    && o.reach == Reach::Value
                    && o.class != NONE
                    && self.cpp.class_at(o.class).destructor
                {
                    self.out.remove(system, m, m + 6)?;
                    self.out.insert(system, m, b"(borrow-mut ")?;
                }
                if o.at == inner {
                    self.operand(m, o.class, o.reach);
                }
                Ok(())
            }
            b"make_unique" => {
                self.advance(system)?;
                self.expect(system, b"<")?;
                let t0 = self.mark();
                self.type_name(system)?;
                self.close_angle(system)?;
                let mut ty = Line::new();
                let t1 = self.mark();
                self.cpp_copy(system, t0, t1, &mut ty)?;
                self.out.truncate(t0);
                self.expect(system, b"(")?;
                let class = self.class_through(ty.get());
                let mut local = Line::new();
                self.cpp_temporary(b"__cap_new.", &mut local);
                let mut line = Line::new();
                line.put(b"(begin (local ");
                line.put(local.get());
                line.put(b" (own ");
                line.put(ty.get());
                line.put(b") (cap-alloc ");
                line.put(ty.get());
                line.put(b"))");
                self.write(system, line.get())?;
                if class != NONE {
                    let k = self.cpp_constructor(class);
                    let (refs, reads, classes) = if k == NONE {
                        (0, 0, [NO_PARAM; PARAMS])
                    } else {
                        let c = self.cpp.member_at(k);
                        (c.references, c.reads, c.classes)
                    };
                    if self.cpp.class_at(class).construct || !self.is(b")") {
                        line.clear();
                        line.put(b" (call ");
                        self.constructor_name(system, class, &mut line)?;
                        line.put(b" (addr-of (deref ");
                        line.put(local.get());
                        line.put(b"))");
                        self.write(system, line.get())?;
                        self.call_arguments(system, refs, reads, &classes)?;
                        self.write(system, b")")?;
                    } else {
                        self.expect(system, b")")?;
                    }
                } else if !self.is(b")") {
                    line.clear();
                    line.put(b" (set! (deref ");
                    line.put(local.get());
                    line.put(b") ");
                    self.write(system, line.get())?;
                    self.assignment_expression(system)?;
                    self.write(system, b")")?;
                    self.expect(system, b")")?;
                } else {
                    self.expect(system, b")")?;
                }
                line.clear();
                line.put(b" (move ");
                line.put(local.get());
                line.put(b"))");
                self.write(system, line.get())?;
                self.operand(m, class, Reach::Own);
                Ok(())
            }
            b"forward" => {
                self.advance(system)?;
                self.expect(system, b"<")?;
                self.write(system, b"(forward ")?;
                self.type_name(system)?;
                self.close_angle(system)?;
                self.expect(system, b"(")?;
                self.write(system, b" ")?;
                self.assignment_expression(system)?;
                self.expect(system, b")")?;
                self.write(system, b")")?;
                Ok(())
            }
            b"make_shared" => {
                self.advance(system)?;
                self.expect(system, b"<")?;
                self.write(system, b"(call std.make_shared ")?;
                self.type_name(system)?;
                self.close_angle(system)?;
                self.expect(system, b"(")?;
                if !self.is(b")") {
                    self.write(system, b" ")?;
                    self.argument_expression_list(system)?;
                }
                self.expect(system, b")")?;
                self.write(system, b")")?;
                Ok(())
            }
            b"shared_ptr" | b"weak_ptr" => {
                let kind_head: &[u8] = if &w[..n] == b"shared_ptr" {
                    b"(shared "
                } else {
                    b"(weak "
                };
                self.advance(system)?;
                self.expect(system, b"<")?;
                self.write(system, kind_head)?;
                self.type_name(system)?;
                self.close_angle(system)?;
                self.write(system, b")")?;
                if self.is(b"(") || self.is(b"{") {
                    let close: &[u8] = if self.is(b"(") { b")" } else { b"}" };
                    self.advance(system)?;
                    self.wrap(system, m, b"(make ")?;
                    if !self.is(close) {
                        self.write(system, b" ")?;
                        self.argument_expression_list(system)?;
                    }
                    self.expect(system, close)?;
                    self.write(system, b")")?;
                }
                Ok(())
            }
            _ => Err(Error::at(
                b"X005",
                &self.t,
                &[
                    b"`std::",
                    &w[..n],
                    b"` is not in the covered C++ subset (specification section 11.4)",
                ],
            )),
        }
    }

    pub(crate) fn call_arguments(
        &mut self,
        system: &mut System,
        refs: u32,
        reads: u32,
        classes: &[u32; PARAMS],
    ) -> Result<(), Error> {
        let mut seen = [NONE; PARAMS];
        self.cpp_arguments(system, refs, reads, classes, &mut seen)?;
        Ok(())
    }

    pub(crate) fn cpp_cast_ahead(&mut self, system: &mut System) -> Result<bool, Error> {
        let start = self.cpp_record(system)?;
        self.advance(system)?;
        let cast = self.is(b"(") || self.is(b"{");
        let r = self.cpp_range(start);
        self.cpp_replay(system, r.start, r.end, NONE)?;
        Ok(cast)
    }

    fn cpp_cast_body(
        &mut self,
        system: &mut System,
        ty: &[u8],
        dependent: bool,
    ) -> Result<(), Error> {
        let close: &[u8] = if self.is(b"{") { b"}" } else { b")" };
        if !self.is(b"(") && !self.is(b"{") {
            return Err(self.expected(b"`(` or `{` after a type"));
        }
        self.advance(system)?;
        let empty = self.is(close);
        self.write(
            system,
            if empty && dependent {
                b"(make "
            } else {
                b"(cast "
            },
        )?;
        self.write(system, ty)?;
        if empty && !dependent {
            self.write(system, b" (the int 0)")?;
        } else if !empty {
            self.write(system, b" ")?;
            self.assignment_expression(system)?;
        }
        self.expect(system, close)?;
        self.write(system, b")")
    }

    pub(crate) fn cpp_cast_operand(
        &mut self,
        system: &mut System,
        m: u64,
        ty_start: u64,
        ty_end: u64,
    ) -> Result<(), Error> {
        let mut ty = Line::new();
        self.cpp_copy(system, ty_start, ty_end, &mut ty)?;
        let mut l = super::lisp::Lisp::new();
        if let Some(n) = l.read(ty.get()) {
            let (class, reach) = self.cpp_reach(&l, n);
            if class != NONE {
                self.operand(m, class, reach);
            }
        }
        Ok(())
    }

    pub(crate) fn cpp_class_enumerator_use(
        &mut self,
        system: &mut System,
        c: usize,
    ) -> Result<bool, Error> {
        let m = self.mark();
        self.expect(system, b":")?;
        self.expect(system, b":")?;
        if self.cpp_is(b"template") {
            self.advance(system)?;
        }
        let (w, n) = self.cpp_word();
        if self.is_name() && self.cpp_class_enumerator(c, &w[..n]) {
            self.cpp_class_constant_write(system, c, &w[..n])?;
            self.advance(system)?;
            return Ok(true);
        }
        let vt = if self.is_name() {
            self.cpp.class_variable_template(c, &w[..n])
        } else {
            NONE
        };
        if vt != NONE {
            self.out.truncate(m);
            self.variable_id(system, vt)?;
            return Ok(true);
        }
        let st = if self.is_name() {
            self.cpp.static_member_template(c, &w[..n])
        } else {
            NONE
        };
        let mut use_st = st != NONE;
        if use_st && self.cpp_static_member(c, &w[..n]) != NONE {
            let look = self.cpp_record(system)?;
            self.advance(system)?;
            let mut prefer_non_tmpl = false;
            if self.is(b"(") {
                self.advance(system)?;
                let mut argc = 0usize;
                if !self.is(b")") {
                    argc = 1;
                    let mut pd = 0u32;
                    while !self.is(b")") || pd > 0 {
                        if self.t.kind == Kind::End {
                            break;
                        }
                        if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                            pd += 1;
                        } else if (self.is(b")") || self.is(b"]") || self.is(b"}")) && pd > 0 {
                            pd -= 1;
                        } else if pd == 0 && self.is(b",") {
                            argc += 1;
                        }
                        self.advance(system)?;
                    }
                }
                let k0 = self.cpp_static_member(c, &w[..n]);
                let ovs = self.cpp.overloads(k0);
                let mut oi = 0usize;
                while oi < ovs.count {
                    let om = self.cpp.member_at(ovs.found[oi]);
                    if om.static_ && om.template == NONE && om.signature.1 > om.signature.0 {
                        let mut sig = Line::new();
                        if self.cpp_get(system, om.signature, &mut sig).is_ok() {
                            let mut sl = super::lisp::Lisp::new();
                            if let Some(sf) = sl.read(sig.get()) {
                                let ps = super::classes::fn_parameters(&sl, sf);
                                if ps != super::lisp::NIL {
                                    let mut pc = 0usize;
                                    let mut p = sl.first(ps);
                                    while p != super::lisp::NIL {
                                        let (_, next) = super::lisp::parameter(&sl, p);
                                        pc += 1;
                                        p = next;
                                    }
                                    if pc == argc {
                                        prefer_non_tmpl = true;
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    oi += 1;
                }
            }
            let r = self.cpp_range(look);
            self.cpp_replay(system, r.start, r.end, NONE)?;
            if prefer_non_tmpl {
                use_st = false;
            }
        }
        if use_st {
            self.out.truncate(m);
            self.template_call(system, st)?;
            return Ok(true);
        }
        let mt = if self.is_name() {
            self.cpp.member_class_template(c, &w[..n])
        } else {
            NONE
        };
        if mt != NONE {
            self.out.truncate(m);
            self.cpp_member_class_template_temp(system, m, mt)?;
            return Ok(true);
        }
        let nc = if self.is_name() {
            self.cpp.nested_class_visible(c, &w[..n])
        } else {
            NONE
        };
        if nc != NONE {
            self.out.truncate(m);
            if self.cpp_scope_ahead(system, nc)? {
                self.advance(system)?;
                return self.cpp_class_enumerator_use(system, nc);
            }
            self.cpp_temporary_object(system, m, nc)?;
            return Ok(true);
        }
        let mtd_cls = if self.is_name() {
            let td = self.cpp.member_typedef_visible(c, &w[..n]);
            if td != NONE {
                let mut ty = [0u8; super::state::TYPE];
                let tl = self.cpp.typedef_type(td, &mut ty);
                self.cpp_class_of_type(&ty[..tl])
            } else {
                NONE
            }
        } else {
            NONE
        };
        if mtd_cls != NONE {
            self.out.truncate(m);
            if self.cpp_scope_ahead(system, mtd_cls)? {
                self.advance(system)?;
                return self.cpp_class_enumerator_use(system, mtd_cls);
            }
            self.cpp_temporary_object(system, m, mtd_cls)?;
            return Ok(true);
        }
        if self.is_name() {
            let mut ftag = NONE;
            let mut ti = 0usize;
            while ti < self.cpp.tag_count {
                if self.cpp.tags[ti].1 == b"enum."
                    && self.cpp.tag_classes[ti] == c
                    && self.cpp.tags[ti].0[..self.cpp.tags[ti].2] == w[..n]
                {
                    ftag = ti;
                    break;
                }
                ti += 1;
            }
            if ftag != NONE {
                self.out.truncate(m);
                self.advance(system)?;
                if self.is(b":") {
                    self.advance(system)?;
                    self.expect(system, b":")?;
                    let (ew, en) = self.cpp_word();
                    let ev = self.cpp_class_enumerator_value(0x4000_0000 | ftag, &ew[..en]);
                    let mut full = Line::new();
                    self.cpp_tag_lisp(ftag, &mut full);
                    let mut line = Line::new();
                    line.put(b"(the ");
                    line.put(full.get());
                    line.put(b" ");
                    if let Some(v) = ev {
                        if v < 0 {
                            line.put(b"-");
                            line.number(v.unsigned_abs() as u64);
                        } else {
                            line.number(v as u64);
                        }
                    } else {
                        line.put(b"0");
                    }
                    line.put(b")");
                    self.cpp_write_line(system, &line)?;
                    self.advance(system)?;
                    return Ok(true);
                }
            }
        }
        let k = if self.is_name() {
            self.cpp_static_member(c, &w[..n])
        } else {
            NONE
        };
        if k == NONE {
            let (mk, sub_steps) = if self.is_name() {
                self.cpp.member(c, &w[..n])
            } else {
                (NONE, 0)
            };
            if mk != NONE {
                let mem = self.cpp.member_at(mk);
                if mem.role == Role::Method
                    && self.cpp.method != NONE
                    && self.cpp.class != NONE
                    && (self.cpp.class == c || self.base_steps(self.cpp.class, c) > 0)
                {
                    let steps = self.base_steps(self.cpp.class, c) + sub_steps;
                    self.advance(system)?;
                    if self.is(b"(") {
                        let mut this = Line::new();
                        this.put(b"this");
                        self.member_call(system, m, &this, self.cpp.class, steps, mk, false)?;
                        return Ok(true);
                    }
                    let mut line = Line::new();
                    line.put(mem.mangled());
                    self.cpp_write_line(system, &line)?;
                    return Ok(true);
                }
                let mut line = Line::new();
                if mem.role == Role::Method {
                    line.put(mem.mangled());
                } else {
                    line.put(self.cpp.class_at(c).lisp());
                    line.put(b".");
                    line.put(&w[..n]);
                }
                self.cpp_write_line(system, &line)?;
                self.advance(system)?;
                if mem.role == Role::Field {
                    self.operand(m, mem.field_class, mem.field_reach);
                }
                return Ok(true);
            }
            return Err(self.cpp_not_covered(b"`S::NAME` other than a known member of class `S`"));
        }
        self.advance(system)?;
        if !self.is(b"(") {
            let member = self.cpp.member_at(k);
            self.cpp.mark_member_used(k);
            self.out.truncate(m);
            self.write(system, member.mangled())?;
            return Ok(true);
        }
        self.static_member_call(system, m, k)?;
        Ok(true)
    }

    fn cpp_dependent_template_member(
        &mut self,
        system: &mut System,
        m: u64,
        arrow: bool,
        template: bool,
    ) -> Result<bool, Error> {
        let start = self.cpp_record(system)?;
        self.advance(system)?;
        let mut taken = self.is(b"<");
        if taken && !template {
            self.advance(system)?;
            taken = self.starts_type_ahead(system)?;
        }
        let r = self.cpp_range(start);
        self.cpp_replay(system, r.start, r.end, NONE)?;
        if !taken {
            return Ok(false);
        }
        self.wrap(
            system,
            m,
            if arrow {
                b"(member (deref "
            } else {
                b"(member "
            },
        )?;
        self.write(system, if arrow { b") " } else { b" " })?;
        self.write_token(system)?;
        self.advance(system)?;
        let mut types = Line::new();
        self.template_arguments(system, super::state::PARAMETERS, &mut types)?;
        if types.overflow {
            return Err(self.cpp_long());
        }
        self.write(system, b" [")?;
        self.write(system, types.get())?;
        self.write(system, b"])")?;
        Ok(true)
    }

    pub(crate) fn cpp_enum_cast(&mut self, system: &mut System, i: usize) -> Result<(), Error> {
        let mut ty = Line::new();
        self.cpp_tag_lisp(i, &mut ty);
        self.advance(system)?;
        self.cpp_cast_body(system, ty.get(), false)
    }

    fn cpp_enumerator_ahead(&mut self, system: &mut System, c: usize) -> Result<bool, Error> {
        self.advance(system)?;
        if self.is(b"<") && (c != NONE || self.skip_angles(system).is_err()) {
            return Ok(false);
        }
        if !self.is(b":") {
            return Ok(false);
        }
        self.advance(system)?;
        if !self.is(b":") {
            return Ok(false);
        }
        self.advance(system)?;
        if self.cpp_is(b"template") {
            self.advance(system)?;
        }
        if !self.is_name() {
            return Ok(false);
        }
        let (w, n) = self.cpp_word();
        let (mk, _) = if c != NONE {
            self.cpp.member(c, &w[..n])
        } else {
            (NONE, 0)
        };
        let static_fn = c != NONE && self.cpp_static_member(c, &w[..n]) != NONE;
        let static_tmpl = c != NONE && self.cpp.static_member_template(c, &w[..n]) != NONE;
        let static_var_tmpl = c != NONE && self.cpp.class_variable_template(c, &w[..n]) != NONE;
        let member_cls_tmpl = c != NONE && self.cpp.member_class_template(c, &w[..n]) != NONE;
        let nested_cls = c != NONE && self.cpp.nested_class_visible(c, &w[..n]) != NONE;
        let member_td_cls = c != NONE && !nested_cls && {
            let td = self.cpp.member_typedef_visible(c, &w[..n]);
            if td != NONE {
                let mut ty = [0u8; super::state::TYPE];
                let tl = self.cpp.typedef_type(td, &mut ty);
                self.cpp_class_of_type(&ty[..tl]) != NONE
            } else {
                false
            }
        };
        let base_method = mk != NONE
            && self.cpp.method != NONE
            && self.cpp.class != NONE
            && self.cpp.member_at(mk).role == Role::Method
            && (self.cpp.class == c || self.base_steps(self.cpp.class, c) > 0);
        let nested_enum = c != NONE && !nested_cls && {
            let mut ftag = false;
            let mut ti = 0usize;
            while ti < self.cpp.tag_count {
                if self.cpp.tags[ti].1 == b"enum."
                    && self.cpp.tag_classes[ti] == c
                    && self.cpp.tags[ti].0[..self.cpp.tags[ti].2] == w[..n]
                {
                    ftag = true;
                    break;
                }
                ti += 1;
            }
            ftag
        };
        let known = c == NONE
            || static_fn
            || static_tmpl
            || static_var_tmpl
            || member_cls_tmpl
            || nested_cls
            || member_td_cls
            || nested_enum
            || base_method
            || self.cpp_class_enumerator(c, &w[..n])
            || mk != NONE;
        self.advance(system)?;
        let is_lparen = self.is(b"(");
        let is_lt = self.is(b"<");
        let is_lbrace = self.is(b"{");
        let double_colon = if self.is(b":") {
            self.advance(system)?;
            self.is(b":")
        } else {
            false
        };
        Ok(known
            && (!is_lparen
                || static_fn
                || static_tmpl
                || member_cls_tmpl
                || nested_cls
                || base_method
                || c == NONE)
            && (!is_lt || static_tmpl || static_var_tmpl || member_cls_tmpl || c == NONE)
            && (!is_lbrace || member_cls_tmpl || nested_cls || member_td_cls || c == NONE)
            && (!double_colon || nested_cls || member_td_cls || nested_enum || c == NONE))
    }

    fn cpp_functional_cast(&mut self, system: &mut System) -> Result<(), Error> {
        let binding = self.cpp.binding_at(self.cpp.bound(self.text()));
        self.advance(system)?;
        let dependent = self.cpp.dependent;
        self.cpp_cast_body(system, binding.lisp(), dependent)
    }

    fn cpp_guide_fixed_before_pack(
        &mut self,
        system: &mut System,
        mt: usize,
    ) -> Result<usize, Error> {
        let kept = self.cpp_keep_spelling();
        let mut gi = 0;
        while gi < self.cpp.guide_count {
            let g = self.cpp.guide_at(gi);
            if g.template == mt && !g.params.is_empty() {
                let mut at = g.params.start;
                let mut depth = 0u32;
                let mut commas = 0usize;
                let mut has_dots = false;
                while at < g.params.end {
                    let (tok, next) = self.cpp_load(system, at)?;
                    at = next;
                    if tok.kind == Kind::Punctuator {
                        let text = &self.pp.text[..tok.length];
                        if text == b"(" || text == b"[" || text == b"{" || text == b"<" {
                            depth += 1;
                        } else if text == b")" || text == b"]" || text == b"}" || text == b">" {
                            depth = depth.saturating_sub(1);
                        } else if depth == 1 && text == b"," {
                            commas += 1;
                        } else if depth == 1 && text == b"..." {
                            has_dots = true;
                            break;
                        }
                    }
                }
                if has_dots {
                    self.cpp_restore_spelling(&kept);
                    return Ok(commas);
                }
            }
            gi += 1;
        }
        self.cpp_restore_spelling(&kept);
        Ok(0)
    }

    pub(crate) fn cpp_kept_lease_result(
        &mut self,
        system: &mut System,
        m: u64,
        result: (u64, u64),
    ) -> Result<(), Error> {
        if result.1 <= result.0 {
            return Ok(());
        }
        let mut text = Line::new();
        self.cpp_get(system, result, &mut text)?;
        self.cpp_lease_result(system, m, text.get())
    }

    pub(crate) fn cpp_lease_result(
        &mut self,
        system: &mut System,
        m: u64,
        result: &[u8],
    ) -> Result<(), Error> {
        let mut l = super::lisp::Lisp::new();
        let r = match l.read(result) {
            Some(r) => r,
            None => return Err(self.cpp_long()),
        };
        let is_rref = l.is(r, b"rref");
        if !l.is(r, b"lease") && !is_rref {
            let (class, reach) = self.cpp_reach(&l, r);
            if class != NONE && (reach == Reach::Pointer || reach == Reach::Value) {
                self.cpp_operand(m, class, reach);
            }
            return Ok(());
        }
        self.wrap(system, m, b"(deref ")?;
        self.write(system, b")")?;
        let referred = if is_rref { l.nth(r, 1) } else { l.nth(r, 2) };
        if referred != super::lisp::NIL {
            let (class, reach) = self.cpp_reach(&l, referred);
            if class != NONE {
                self.cpp_operand(m, class, reach);
            }
        }
        Ok(())
    }

    pub(crate) fn cpp_member_call(
        &mut self,
        system: &mut System,
        m: u64,
        this: &Line,
        c: usize,
        steps: usize,
        k: usize,
    ) -> Result<(), Error> {
        self.member_call(system, m, this, c, steps, k, true)
    }

    pub(crate) fn cpp_member_callee(
        &mut self,
        system: &mut System,
        k: usize,
        line: &mut Line,
    ) -> Result<[u32; super::state::PARAMS], Error> {
        let member = self.cpp.member_at(k);
        let mut classes = member.classes;
        let found = if (member.role == Role::Method || member.role == Role::Constructor)
            && member.template == NONE
        {
            self.cpp.overloads(k)
        } else {
            super::state::Candidates::new()
        };
        if found.count < 2 {
            line.put(member.mangled());
            return Ok(classes);
        }
        if found.overflow {
            return Err(Error::at(
                b"R010",
                &self.t,
                &[b"too many overloads of one member function"],
            ));
        }
        let shared = self.cpp.member_at(found.found[1]).mangled() == member.mangled();
        if !shared {
            line.put(b"(overload \"");
            if member.role == Role::Constructor {
                line.put(self.cpp.class_at(member.class).name());
            } else {
                line.put(member.name());
            }
            line.put(b"\"");
        }
        if self.cpp_overloads_differ(system, k)? {
            let owner_cls = self.cpp.class_at(member.class);
            return Err(Error::at(
                b"X005",
                &self.t,
                &[
                    b"overloads of member `",
                    if member.role == Role::Constructor {
                        owner_cls.name()
                    } else {
                        member.name()
                    },
                    b"` that differ in which parameters are references, or in returning one, are not in the covered C++ subset",
                ],
            ));
        }
        let copy = self.cpp_is_copy_constructor(k) || self.cpp_is_move_constructor(k);
        let mut i = 0;
        while i < found.count {
            let o = self.cpp.member_at(found.found[i]);
            if o.deleted
                || (o.role == Role::Constructor
                    && !copy
                    && (self.cpp_is_copy_constructor(found.found[i])
                        || self.cpp_is_move_constructor(found.found[i])))
            {
                i += 1;
                continue;
            }
            let mut p = 0;
            while p < super::state::PARAMS {
                if o.classes[p] != classes[p] {
                    classes[p] = super::state::NO_PARAM;
                }
                p += 1;
            }
            self.cpp.mark_member_used(found.found[i]);
            if !shared {
                line.put(b" ");
                line.put(o.mangled());
            }
            i += 1;
        }
        if shared {
            line.put(member.mangled());
        } else {
            line.put(b")");
        }
        Ok(classes)
    }

    fn cpp_member_class_template_temp(
        &mut self,
        system: &mut System,
        m: u64,
        mt: usize,
    ) -> Result<(), Error> {
        let at = self.t;
        self.advance(system)?;
        let tp = self.cpp.template_at(mt);
        if self.is(b"<") {
            let mut types = Line::new();
            self.cpp.arguments_of = mt;
            let limit = if tp.pack != NONE {
                super::state::PARAMETERS
            } else {
                tp.count
            };
            let count = self.template_arguments(system, limit, &mut types)?;
            let row = if tp.pack != NONE {
                let arity = count.saturating_sub(tp.pack);
                self.cpp_class_pack_row(system, mt, arity, &at)?
            } else {
                mt
            };
            let cls = self.instance_for(system, row, types.get(), &at)?;
            if self.is(b":") {
                self.cpp_class_enumerator_use(system, cls)?;
                return Ok(());
            }
            return self.cpp_temporary_object_args(system, m, cls);
        }
        if !self.is(b"(") && !self.is(b"{") {
            return Err(self.cpp_not_covered(b"a class name used as a value"));
        }
        if tp.pack != NONE {
            let brace = self.is(b"{");
            let open_tok: &[u8] = if brace { b"{" } else { b"(" };
            let close_tok: &[u8] = if brace { b"}" } else { b")" };
            let start = self.cpp_record(system)?;
            let mut depth = 0u32;
            let mut argc = 0usize;
            let mut non_empty = false;
            loop {
                if self.t.kind == Kind::End {
                    self.cpp_stop();
                    return Err(self.expected(b"the end of constructor arguments"));
                }
                if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                    if depth == 0 && self.is(open_tok) {
                        depth = 1;
                        self.advance(system)?;
                        continue;
                    }
                    depth += 1;
                    non_empty = true;
                } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                    depth = depth.saturating_sub(1);
                    let done = depth == 0 && self.is(close_tok);
                    self.advance(system)?;
                    if done {
                        break;
                    }
                    continue;
                } else if depth == 1 && self.is(b",") {
                    argc += 1;
                } else if depth >= 1 {
                    non_empty = true;
                }
                self.advance(system)?;
            }
            if non_empty {
                argc += 1;
            }
            let r = self.cpp_range(start);
            let fixed = self.cpp_guide_fixed_before_pack(system, mt)?;
            let pack_arity = argc.saturating_sub(fixed);
            let mut types = Line::new();
            if pack_arity > 0 && !brace {
                let snap = self.cpp_snapshot();
                let out_mark = self.mark();
                let hoisted_mark = self.hoisted.length();
                let prev_sfinae = self.cpp.sfinae;
                self.cpp.sfinae = true;
                let replay_depth = self.cpp_replay(system, r.start, r.end, NONE)?;
                let parsed = self.cpp_read_arguments(system);
                self.cpp.sfinae = prev_sfinae;
                if parsed.is_err() {
                    let _ = self.cpp_abandon(system, replay_depth);
                }
                let args = parsed?;
                let mut l = super::lisp::Lisp::new();
                if let Some(mut node) = l.read(args.types.get()) {
                    let mut ai = 0usize;
                    let mut written = 0usize;
                    while node != super::lisp::NIL {
                        if ai >= fixed {
                            if written > 0 {
                                types.put(b" ");
                            }
                            types.put(l.bytes(node));
                            written += 1;
                        }
                        node = l.next(node);
                        ai += 1;
                    }
                }
                self.cpp_restore(system, &snap)?;
                self.out.truncate(out_mark);
                self.hoisted.truncate(hoisted_mark);
            }
            let row = self.cpp_class_pack_row(system, mt, pack_arity, &at)?;
            let cls = self.instance_for(system, row, types.get(), &at)?;
            self.cpp_replay(system, r.start, r.end, NONE)?;
            return self.cpp_temporary_object_args(system, m, cls);
        }
        if let Some(cls) = self.cpp_ctad_deduce(system, mt, false, &at)? {
            return self.cpp_temporary_object_args(system, m, cls);
        }
        Err(self.cpp_not_covered(b"a class template used without arguments"))
    }

    pub(crate) fn cpp_member_returns_lease(
        &mut self,
        system: &mut System,
        signature: (u64, u64),
    ) -> Result<bool, Error> {
        let mut sig = Line::new();
        self.cpp_get(system, signature, &mut sig)?;
        let mut l = super::lisp::Lisp::new();
        let form = match l.read(sig.get()) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let params = super::classes::fn_parameters(&l, form);
        if params == super::lisp::NIL {
            return Ok(false);
        }
        let result = l.next(params);
        Ok(result != super::lisp::NIL && l.bytes(result).starts_with(b"(lease "))
    }

    pub(crate) fn cpp_operand(&mut self, at: u64, class: usize, reach: Reach) {
        self.operand(at, class, reach);
    }

    fn cpp_pick_member_call(
        &mut self,
        system: &mut System,
        class: usize,
        name: &[u8],
    ) -> Result<(usize, usize), Error> {
        let (kn, sn) = self.cpp.member_prefer(class, name, false);
        let (kt, st) = self.cpp.member_prefer(class, name, true);
        if kn != NONE && kt != NONE && self.cpp.member_at(kn).role != Role::Field {
            let save = self.cpp_record(system)?;
            self.advance(system)?;
            let mut arity = 0usize;
            if !self.is(b")") {
                arity = 1;
                let mut pdepth = 0u32;
                let mut adepth = 0u32;
                let mut prev_name = false;
                while self.t.kind != Kind::End {
                    let is_n = self.t.kind == Kind::Identifier || self.t.kind == Kind::TypedefName;
                    if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                        pdepth += 1;
                    } else if self.is(b")") {
                        if pdepth == 0 {
                            break;
                        }
                        pdepth -= 1;
                    } else if self.is(b"]") || self.is(b"}") {
                        pdepth = pdepth.saturating_sub(1);
                    } else if pdepth == 0 && self.is(b"<") && (adepth > 0 || prev_name) {
                        adepth += 1;
                    } else if pdepth == 0 && self.is(b">") && adepth > 0 {
                        adepth -= 1;
                    } else if pdepth == 0 && self.is(b">>") && adepth >= 2 {
                        adepth -= 2;
                    } else if pdepth == 0 && adepth == 0 && self.is(b",") {
                        arity += 1;
                    }
                    prev_name = is_n;
                    self.advance(system)?;
                }
            }
            let r = self.cpp_range(save);
            self.cpp_replay(system, r.start, r.end, NONE)?;
            let found = self.cpp.overloads(kn);
            let mut fits = false;
            let mut fi = 0usize;
            while fi < found.count {
                let o = self.cpp.member_at(found.found[fi]);
                if o.template == NONE && !o.deleted {
                    let max_p = self.cpp_sig_param_count(system, o.signature)?;
                    if arity <= max_p {
                        fits = true;
                        break;
                    }
                }
                fi += 1;
            }
            if !fits {
                return Ok((kt, st));
            }
        }
        if kn != NONE {
            Ok((kn, sn))
        } else {
            Ok((kt, st))
        }
    }

    pub(crate) fn cpp_postfix(&mut self, system: &mut System, m: u64) -> Result<bool, Error> {
        if self.is(b"(") {
            if self.cpp_consteval_call(system, m)? {
                return Ok(true);
            }
            return self.cpp_call_operator(system, m);
        }
        if self.is(b"[") {
            return self.cpp_subscript_operator(system, m);
        }
        if self.is(b"++") || self.is(b"--") {
            let o = self.cpp.operand;
            if o.at == m
                && o.end == self.mark()
                && o.class != NONE
                && (o.reach == Reach::Value || o.reach == Reach::Reference)
            {
                let op_name: &[u8] = if self.is(b"++") {
                    b"operator++"
                } else {
                    b"operator--"
                };
                let (k, steps) = self.cpp.member(o.class, op_name);
                if k != NONE {
                    self.advance(system)?;
                    let mut head = Line::new();
                    head.put(b"(call ");
                    let _ = self.cpp_member_callee(system, k, &mut head)?;
                    head.put(b" ");
                    let mut i = 0;
                    while i < steps {
                        head.put(b"(addr-of (field (deref ");
                        i += 1;
                    }
                    head.put(b"(addr-of ");
                    self.wrap(system, m, head.get())?;
                    self.write(system, b")")?;
                    let mut i = 0;
                    while i < steps {
                        self.write(system, b") __base))")?;
                        i += 1;
                    }
                    self.write(system, b" (the int 0))")?;
                    let sig = self.cpp.member_at(k).signature;
                    self.cpp_reference_result(system, m, sig)?;
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        if !self.is(b".") && !self.is(b"->") {
            return Ok(false);
        }
        let arrow = self.is(b"->");
        let o = self.cpp.operand;
        let known = o.at == m && o.end == self.mark() && o.class != NONE;
        self.advance(system)?;
        if self.is(b"*") {
            self.advance(system)?;
            if arrow {
                self.wrap(system, m, b"(deref ")?;
                self.write(system, b")")?;
            }
            let pm0 = self.mark();
            self.write(system, b" ")?;
            self.primary_expression(system)?;
            let _ = pm0;
            if self.is(b"(") {
                self.advance(system)?;
                self.wrap(system, m, b"(member-call ")?;
                if !self.is(b")") {
                    self.write(system, b" ")?;
                    self.argument_expression_list(system)?;
                }
                self.expect(system, b")")?;
                self.write(system, b")")?;
            } else {
                self.wrap(system, m, b"(member-access ")?;
                self.write(system, b")")?;
            }
            self.cpp.operand.at = u64::MAX;
            return Ok(true);
        }
        if self.is(b"~") {
            self.advance(system)?;
            if !self.is_name() {
                return Err(self.expected(b"a destructor name after `~`"));
            }
            let (dw, dn) = self.cpp_word();
            let dc = if known {
                o.class
            } else {
                self.cpp_class_or_typedef(&dw[..dn])
            };
            self.advance(system)?;
            self.expect(system, b"(")?;
            self.expect(system, b")")?;
            if dc == NONE && !self.cpp.dependent && !self.cpp.generic {
                self.wrap(system, m, b"(cast void ")?;
                self.write(system, b")")?;
                self.cpp.operand.at = u64::MAX;
                return Ok(true);
            }
            let mut head = Line::new();
            head.put(b"(call ");
            if dc != NONE {
                self.destructor_name(dc, &mut head);
            } else {
                head.put(&dw[..dn]);
                head.put(b".~");
                head.put(&dw[..dn]);
            }
            if arrow {
                head.put(b" ");
            } else {
                head.put(b" (addr-of ");
            }
            self.wrap(system, m, head.get())?;
            self.write(system, if arrow { b")" } else { b"))" })?;
            self.cpp.operand.at = u64::MAX;
            return Ok(true);
        }
        let template = self.cpp_is(b"template");
        if template {
            self.advance(system)?;
        }
        if !self.is_name() {
            return Err(self.expected(b"a member name"));
        }
        let (w, n) = self.cpp_word();
        let name = &w[..n];
        if self.cpp.trial && !known {
            return Err(Error::at(
                b"X006",
                &self.t,
                &[b"member `", name, b"` of something that is not a class"],
            ));
        }
        let mut o = o;
        let mut fits = known
            && if arrow {
                o.reach == Reach::Pointer || o.reach == Reach::Own
            } else {
                o.reach == Reach::Value || o.reach == Reach::Reference
            };
        if !fits && known && arrow && (o.reach == Reach::Value || o.reach == Reach::Reference) {
            let mut hops = 0usize;
            while hops < 8
                && o.class != NONE
                && (o.reach == Reach::Value || o.reach == Reach::Reference)
            {
                let op_at = self.t;
                self.cpp_complete_pending_class(system, o.class, &op_at)?;
                let (op_k, op_steps) = self.cpp.member(o.class, b"operator->");
                if op_k == NONE || self.cpp.member_at(op_k).role != Role::Method {
                    break;
                }
                self.cpp.mark_member_used(op_k);
                let op_member = self.cpp.member_at(op_k);
                let end = self.mark();
                self.cpp_materialize_this(system, o.class, m, end)?;
                let end = self.mark();
                let mut object = Line::new();
                self.cpp_copy(system, m, end, &mut object)?;
                let mut call = Line::new();
                call.put(b"(call ");
                call.put(op_member.mangled());
                if op_steps == 0 {
                    call.put(b" ");
                    call.put(object.get());
                    call.put(b")");
                } else {
                    call.put(b" (addr-of ");
                    let mut bi = 0;
                    while bi < op_steps {
                        call.put(b"(field ");
                        bi += 1;
                    }
                    call.put(b"(deref ");
                    call.put(object.get());
                    call.put(b")");
                    bi = 0;
                    while bi < op_steps {
                        call.put(b" __base)");
                        bi += 1;
                    }
                    call.put(b"))");
                }
                if call.overflow {
                    return Err(self.cpp_long());
                }
                self.out.truncate(m);
                self.cpp_write_line(system, &call)?;
                self.cpp.operand.class = NONE;
                self.cpp_reference_result(system, m, op_member.signature)?;
                o = self.cpp.operand;
                if o.at == m
                    && o.end == self.mark()
                    && o.class != NONE
                    && (o.reach == Reach::Pointer || o.reach == Reach::Own)
                {
                    fits = true;
                    break;
                }
                hops += 1;
            }
        }
        if !fits {
            if known && !arrow && o.reach == Reach::Own {
                return self.unique_member(system, m, name);
            }
            if self.cpp.dependent
                && !known
                && self.cpp_dependent_template_member(system, m, arrow, template)?
            {
                return Ok(true);
            }
            if !arrow && !known && self.cpp_coro_handle_call(system, m, name)? {
                return Ok(true);
            }
            if arrow {
                self.wrap(system, m, b"(field (deref ")?;
                self.write(system, b") ")?;
            } else {
                self.wrap(system, m, b"(field ")?;
                self.write(system, b" ")?;
            }
            self.write_token(system)?;
            self.advance(system)?;
            self.write(system, b")")?;
            return Ok(true);
        }
        let at = self.t;
        self.cpp_complete_pending_class(system, o.class, &at)?;
        let mut lookup_class = o.class;
        let mut qualified_base = false;
        let mut qname_buf = [0u8; super::state::NAME];
        let mut qname_len = 0usize;
        {
            let qsave = self.cpp_record(system)?;
            self.advance(system)?;
            let mut is_qual = false;
            if self.is(b":") {
                self.advance(system)?;
                is_qual = self.is(b":");
            } else if self.is(b"<") {
                let mut depth = 1u32;
                self.advance(system)?;
                while depth > 0 && self.t.kind != Kind::End {
                    if self.is(b"<") {
                        depth += 1;
                    } else if self.is(b">") {
                        depth -= 1;
                    } else if self.is(b">>") {
                        depth = depth.saturating_sub(2);
                    }
                    self.advance(system)?;
                }
                if self.is(b":") {
                    self.advance(system)?;
                    is_qual = self.is(b":");
                }
            }
            let qr = self.cpp_range(qsave);
            self.cpp_replay(system, qr.start, qr.end, NONE)?;
            if is_qual {
                let mut qual_cls = NONE;
                let cls_ns = self.cpp.class_at(o.class).namespace;
                let mut tmpl = self.cpp.class_template(name);
                if tmpl == NONE && cls_ns != GLOBAL {
                    tmpl = self.cpp.class_template_in(cls_ns, name);
                }
                self.advance(system)?;
                if self.is(b"<") && tmpl != NONE {
                    qual_cls = self.template_id(system, tmpl, &at)?;
                } else if self.is(b"<") {
                    self.skip_angles(system)?;
                } else {
                    qual_cls = self.cpp_class_or_typedef(name);
                }
                self.expect(system, b":")?;
                self.expect(system, b":")?;
                if self.cpp_is(b"template") {
                    self.advance(system)?;
                }
                if !self.is_name() {
                    return Err(self.expected(b"a member name after `::`"));
                }
                let (mw, mn) = self.cpp_word();
                let copy_n = mn.min(qname_buf.len());
                qname_buf[..copy_n].copy_from_slice(&mw[..copy_n]);
                qname_len = copy_n;
                if qual_cls != NONE {
                    self.cpp_complete_pending_class(system, qual_cls, &at)?;
                    lookup_class = qual_cls;
                    qualified_base = true;
                }
            }
        }
        let name: &[u8] = if qname_len > 0 {
            &qname_buf[..qname_len]
        } else {
            name
        };
        let (mut k, mut steps) = self.cpp.member(lookup_class, name);
        if k != NONE && lookup_class != o.class {
            let base_dist = self.base_steps(o.class, lookup_class);
            if base_dist > 0 {
                steps += base_dist;
            }
        }
        if k == NONE {
            let st = self.cpp.static_member_template(lookup_class, name);
            if st != NONE {
                self.out.truncate(m);
                self.template_call(system, st)?;
                return Ok(true);
            }
            if self.cpp_class_enumerator(lookup_class, name) {
                self.out.truncate(m);
                self.cpp_class_constant_write(system, lookup_class, name)?;
                self.advance(system)?;
                return Ok(true);
            }
            return Err(Error::at(
                b"X006",
                &self.t,
                &[
                    b"no member `",
                    name,
                    b"` in class `",
                    self.cpp.class_at(lookup_class).name(),
                    b"`",
                ],
            ));
        }
        self.advance(system)?;
        if self.is(b"<") {
            let (kt, st) = self.cpp.member_prefer(lookup_class, name, true);
            if kt != NONE {
                k = kt;
                steps = st;
                if lookup_class != o.class {
                    let base_dist = self.base_steps(o.class, lookup_class);
                    if base_dist > 0 {
                        steps += base_dist;
                    }
                }
            }
        } else if self.is(b"(") {
            let (kn, sn) = self.cpp_pick_member_call(system, lookup_class, name)?;
            if kn != NONE {
                k = kn;
                steps = sn;
                if lookup_class != o.class {
                    let base_dist = self.base_steps(o.class, lookup_class);
                    if base_dist > 0 {
                        steps += base_dist;
                    }
                }
            }
        }
        let deduced = self.cpp.member_at(k).template != NONE && self.is(b"(");
        let explicit = self.cpp.member_at(k).template != NONE && !deduced;
        let k = if deduced {
            k
        } else {
            let mut recv_expr = Line::new();
            let end_m = self.mark();
            self.cpp_copy(system, m, end_m, &mut recv_expr)?;
            self.cpp_member_instance_for(system, k, o.class, recv_expr.get())?
        };
        let member = self.cpp.member_at(k);
        if member.role == Role::Field {
            let mut bpath = [0usize; 8];
            let mut blen = 0usize;
            let has_path = member.class != o.class
                && self.find_base_path(o.class, member.class, &mut bpath, &mut blen);
            let depth = if has_path { blen } else { steps };
            if arrow {
                self.wrap(system, m, b"(deref ")?;
                self.write(system, b")")?;
            }
            let mut i = 0;
            while i <= depth {
                self.wrap(system, m, b"(field ")?;
                i += 1;
            }
            if has_path {
                let mut cur_cls = o.class;
                i = 0;
                while i < blen {
                    let cl = self.cpp.class_at(cur_cls);
                    let mut bn = Line::new();
                    bn.put(b" ");
                    super::support::put_base_field_name(&cl, bpath[i], &mut bn);
                    bn.put(b")");
                    self.write(system, bn.get())?;
                    cur_cls = if cl.base_count > 0 {
                        cl.bases[bpath[i]]
                    } else {
                        cl.base
                    };
                    i += 1;
                }
            } else {
                i = 0;
                while i < steps {
                    self.write(system, b" __base)")?;
                    i += 1;
                }
            }
            self.write(system, b" ")?;
            self.write(system, name)?;
            self.write(system, b")")?;
            if member.field_reach == Reach::Reference {
                self.wrap(system, m, b"(deref ")?;
                self.write(system, b")")?;
            }
            self.operand(m, member.field_class, member.field_reach);
            return Ok(true);
        }
        if !self.is(b"(") {
            if member.static_ {
                self.cpp.mark_member_used(k);
                self.out.truncate(m);
                self.write(system, member.mangled())?;
                return Ok(true);
            }
            return Err(self.cpp_not_covered(b"pointers to member functions"));
        }
        let end = self.mark();
        if !arrow {
            self.cpp_materialize_this(system, o.class, m, end)?;
        }
        let mut object = Line::new();
        let end = self.mark();
        if arrow && o.reach == Reach::Own {
            object.put(b"(addr-of (deref ");
        }
        self.cpp_copy(system, m, end, &mut object)?;
        if arrow && o.reach == Reach::Own {
            object.put(b"))");
        }
        if deduced {
            let mut base_obj = Line::new();
            if self.cpp.member_at(k).explicit_this {
                base_obj.put(object.get());
            } else {
                let mut i = 0;
                while i < steps {
                    base_obj.put(b"(addr-of (field (deref ");
                    i += 1;
                }
                base_obj.put(object.get());
                i = 0;
                while i < steps {
                    base_obj.put(b") __base))");
                    i += 1;
                }
            }
            self.generic_call(system, m, &base_obj, k, o.class)?;
            return Ok(true);
        }
        let dispatch = !qualified_base && (arrow || o.reach == Reach::Reference);
        let (kt_fb, st_fb) = if !explicit && !self.cpp.generic && !self.cpp.dependent {
            self.cpp.member_prefer(lookup_class, name, true)
        } else {
            (NONE, 0)
        };
        let st_fb = if kt_fb != NONE && lookup_class != o.class {
            let base_dist = self.base_steps(o.class, lookup_class);
            if base_dist > 0 {
                st_fb + base_dist
            } else {
                st_fb
            }
        } else {
            st_fb
        };
        if kt_fb != NONE && self.cpp.member_at(kt_fb).template != NONE {
            let hoisted_mark = self.hoisted.length();
            let args_range = self.cpp_record_paren_args(system)?;
            let replay_depth = self.cpp_replay(
                system,
                args_range.start,
                args_range.end,
                self.cpp.instance,
            )?;
            let (fulls, temps) = (self.cpp.full_count, self.cpp.temp_count);
            let (direct, arguments) = (self.cpp.direct, self.cpp.arguments);
            let scope_depth = self.scope.depth;
            match self.member_call(system, m, &object, o.class, steps, k, dispatch) {
                Ok(()) => {}
                Err(e) if e.code == b"X005" || e.code == b"X006" => {
                    self.out.truncate(m);
                    self.hoisted.truncate(hoisted_mark);
                    self.cpp.full_count = fulls;
                    self.cpp.temp_count = temps;
                    self.cpp.direct = direct;
                    self.cpp.arguments = arguments;
                    while self.scope.depth > scope_depth {
                        let _ = self.scope.leave(system);
                    }
                    self.cpp_abandon(system, replay_depth)?;
                    self.cpp_replay(
                        system,
                        args_range.start,
                        args_range.end,
                        self.cpp.instance,
                    )?;
                    let mut base_obj = Line::new();
                    if self.cpp.member_at(kt_fb).explicit_this {
                        base_obj.put(object.get());
                    } else {
                        let mut i = 0;
                        while i < st_fb {
                            base_obj.put(b"(addr-of (field (deref ");
                            i += 1;
                        }
                        base_obj.put(object.get());
                        i = 0;
                        while i < st_fb {
                            base_obj.put(b") __base))");
                            i += 1;
                        }
                    }
                    self.generic_call(system, m, &base_obj, kt_fb, o.class)?;
                    return Ok(true);
                }
                Err(e) => {
                    return Err(e);
                }
            }
        } else {
            self.member_call(system, m, &object, o.class, steps, k, dispatch)?;
        }
        if explicit {
            self.wrap(system, m, super::templates::EXPLICIT_ARGS)?;
            if self.cpp.operand.at == m {
                self.cpp.operand.end = self.mark();
            }
        }
        Ok(true)
    }

    pub(crate) fn cpp_primary(&mut self, system: &mut System) -> Result<bool, Error> {
        let m = self.mark();
        if self.t.kind == Kind::Keyword {
            let ty: Option<&[u8]> = match self.t.keyword {
                crate::lex::keyword::Keyword::Int => Some(b"int"),
                crate::lex::keyword::Keyword::Unsigned => Some(b"unsigned"),
                crate::lex::keyword::Keyword::Signed => Some(b"int"),
                crate::lex::keyword::Keyword::Long => Some(b"long"),
                crate::lex::keyword::Keyword::Short => Some(b"short"),
                crate::lex::keyword::Keyword::Char => Some(b"char"),
                crate::lex::keyword::Keyword::Bool => Some(b"_Bool"),
                crate::lex::keyword::Keyword::Float => Some(b"float"),
                crate::lex::keyword::Keyword::Double => Some(b"double"),
                _ => None,
            };
            if let Some(ty) = ty {
                let start = self.cpp_record(system)?;
                self.advance(system)?;
                let mut full_ty = Line::new();
                full_ty.put(ty);
                if ty == b"unsigned" && self.is_keyword(crate::lex::keyword::Keyword::Int) {
                    self.advance(system)?;
                } else if ty == b"unsigned" && self.is_keyword(crate::lex::keyword::Keyword::Long) {
                    self.advance(system)?;
                    full_ty.clear();
                    full_ty.put(b"unsigned-long");
                    if self.is_keyword(crate::lex::keyword::Keyword::Long) {
                        self.advance(system)?;
                        full_ty.clear();
                        full_ty.put(b"unsigned-long-long");
                    }
                } else if ty == b"long" && self.is_keyword(crate::lex::keyword::Keyword::Long) {
                    self.advance(system)?;
                    full_ty.clear();
                    full_ty.put(b"long-long");
                }
                let is_cast = self.is(b"(") || self.is(b"{");
                if is_cast {
                    let _ = self.cpp_stop();
                    self.cpp_cast_body(system, full_ty.get(), false)?;
                    return Ok(true);
                }
                let r = self.cpp_range(start);
                self.cpp_replay(system, r.start, r.end, NONE)?;
            }
        }
        if self.is(b"[") {
            self.cpp_lambda(system, m)?;
            return Ok(true);
        }
        if self.cpp_is(b"requires") {
            self.cpp_requires_expression(system)?;
            return Ok(true);
        }
        if self.is(b":") {
            self.advance(system)?;
            self.expect(system, b":")?;
            if self.cpp_is(b"new") {
                self.new_expression(system)?;
                return Ok(true);
            }
            if self.cpp_is(b"delete") {
                self.delete_expression(system)?;
                return Ok(true);
            }
            if self.is_name() && !self.cpp_is(b"operator") {
                let (w, k) = self.cpp_word();
                let mut found = super::state::Candidates::new();
                self.cpp
                    .qualified(GLOBAL, &w[..k], &mut found, super::state::USING_STEPS);
                let found_global =
                    self.cpp
                        .type_in(GLOBAL, &w[..k], self.scope.depth, super::state::USING_STEPS);
                let is_nothing = match found_global {
                    super::state::Found::Nothing => true,
                    _ => false,
                };
                if found.count == 0
                    && self.cpp.namespace_in(GLOBAL, &w[..k]) == NONE
                    && self.cpp.template_in(GLOBAL, &w[..k]) == NONE
                    && self.cpp.global_in(
                        GLOBAL,
                        &w[..k],
                        self.scope.depth,
                        super::state::USING_STEPS,
                    ) == NONE
                    && is_nothing
                {
                    return Ok(false);
                }
            }
            self.qualified_id(system, m, GLOBAL)?;
            return Ok(true);
        }
        if self.cpp_pack_primary(system)? {
            return Ok(true);
        }
        if self.cpp_is(b"typename") {
            self.advance(system)?;
        }
        if self.t.kind == Kind::TypedefName && self.cpp_dependent_primary(system)? {
            return Ok(true);
        }
        if self.t.kind == Kind::TypedefName {
            if self.cpp.class != NONE {
                let (w, n) = self.cpp_word();
                if self.cpp_class_enumerator(self.cpp.class, &w[..n]) {
                    self.cpp_class_constant_write(system, self.cpp.class, &w[..n])?;
                    self.advance(system)?;
                    return Ok(true);
                }
            }
            let ns = self.cpp_namespace_here();
            if self.text() == b"std" && ns == NONE {
                self.standard_expression(system)?;
                return Ok(true);
            }
            if ns != NONE {
                self.advance(system)?;
                self.expect(system, b":")?;
                self.expect(system, b":")?;
                self.qualified_id(system, m, ns)?;
                return Ok(true);
            }
            let found = self.cpp.type_named(self.text(), self.scope.depth);
            if self.cpp_scoped_enumerator_use(system, found)? {
                return Ok(true);
            }
            if let super::state::Found::Tag(i) = found
                && self.cpp.tags[i].1 == b"enum."
                && self.cpp_cast_ahead(system)?
            {
                self.cpp_enum_cast(system, i)?;
                return Ok(true);
            }
            let bound = self.cpp.bound_class(self.cpp.bound(self.text()));
            let class = if bound != NONE {
                bound
            } else {
                self.cpp_class_or_typedef(self.text())
            };
            if class != NONE {
                let at = self.t;
                self.cpp_complete_pending_class(system, class, &at)?;
            }
            if class != NONE && self.cpp_class_scoped_enumerator(system, class)? {
                return Ok(true);
            }
            if class != NONE && self.cpp_scope_ahead(system, class)? {
                self.advance(system)?;
                return self.cpp_class_enumerator_use(system, class);
            }
            let member_td = self.cpp.class != NONE
                && self.cpp.member_typedef_visible(self.cpp.class, self.text()) != NONE;
            let t = if member_td {
                NONE
            } else if self.cpp.class != NONE
                && self.cpp.member_class_template(self.cpp.class, self.text()) != NONE
            {
                self.cpp.member_class_template(self.cpp.class, self.text())
            } else {
                self.cpp.class_template(self.text())
            };
            if class == NONE && t == NONE {
                let at_id = self.cpp.type_template(self.text(), true);
                if at_id != NONE {
                    let start = self.cpp_record(system)?;
                    let token = self.t;
                    self.advance(system)?;
                    let has_angle = self.is(b"<");
                    let r = self.cpp_range(start);
                    self.cpp_replay(system, r.start, r.end, NONE)?;
                    if has_angle {
                        self.advance(system)?;
                        let mut named = Line::new();
                        self.cpp_alias_type_name(system, at_id, &token, &mut named)?;
                        let cls = self.cpp.class_unqualified(named.get());
                        if cls != NONE {
                            if self.is(b":") {
                                return self.cpp_class_enumerator_use(system, cls);
                            }
                            if self.is(b"(") || self.is(b"{") {
                                self.cpp_temporary_object_args(system, m, cls)?;
                                return Ok(true);
                            }
                        }
                    }
                }
            }
            let is_template_use = t != NONE
                && (class == NONE || {
                    let s0 = self.cpp_record(system)?;
                    self.advance(system)?;
                    let ang = self.is(b"<");
                    let r0 = self.cpp_range(s0);
                    self.cpp_replay(system, r0.start, r0.end, NONE)?;
                    ang
                });
            if is_template_use {
                if self.cpp_scope_ahead(system, NONE)? {
                    let token = self.t;
                    self.advance(system)?;
                    if self.cpp.dependent {
                        let mut types = Line::new();
                        self.cpp.arguments_of = t;
                        self.template_arguments(system, super::state::PARAMETERS, &mut types)?;
                        if types.overflow {
                            return Err(self.cpp_long());
                        }
                        if self.dependent_arguments(system, types.get())? {
                            let mut base = Line::new();
                            base.put(b"(instance ");
                            let tp = self.cpp.template_at(t);
                            self.cpp_put_item(tp.namespace, tp.name(), &mut base);
                            if types.length > 0 {
                                base.put(b" ");
                                base.put(types.get());
                            }
                            base.put(b")");
                            let mut line = Line::new();
                            self.dependent_member(
                                system,
                                base.get(),
                                &token,
                                b"(member-value ",
                                &mut line,
                            )?;
                            if base.overflow || line.overflow {
                                return Err(self.cpp_long());
                            }
                            self.cpp_write_line(system, &line)?;
                            return Ok(true);
                        }
                        let c = self.instance_for(system, t, types.get(), &token)?;
                        return self.cpp_class_enumerator_use(system, c);
                    }
                    let c = self.template_id(system, t, &token)?;
                    return self.cpp_class_enumerator_use(system, c);
                }
                let start = self.cpp_record(system)?;
                let token = self.t;
                self.advance(system)?;
                let has_angle = self.is(b"<");
                let has_ctad = !has_angle && (self.is(b"(") || self.is(b"{"));
                let r = self.cpp_range(start);
                self.cpp_replay(system, r.start, r.end, NONE)?;
                if has_angle {
                    self.advance(system)?;
                    if self.cpp.dependent {
                        let mut types = Line::new();
                        self.cpp.arguments_of = t;
                        self.template_arguments(system, super::state::PARAMETERS, &mut types)?;
                        if types.overflow {
                            return Err(self.cpp_long());
                        }
                        if self.dependent_arguments(system, types.get())? {
                            let mut head = Line::new();
                            head.put(b"(call (instance ");
                            let tp = self.cpp.template_at(t);
                            self.cpp_put_item(tp.namespace, tp.name(), &mut head);
                            if types.length > 0 {
                                head.put(b" ");
                                head.put(types.get());
                            }
                            head.put(b")");
                            if head.overflow {
                                return Err(self.cpp_long());
                            }
                            self.cpp_write_line(system, &head)?;
                            if self.is(b"(") || self.is(b"{") {
                                let close: &[u8] = if self.is(b"{") { b"}" } else { b")" };
                                self.advance(system)?;
                                while !self.is(close) && self.t.kind != Kind::End {
                                    self.write(system, b" ")?;
                                    self.assignment_expression(system)?;
                                    if !self.is(b",") {
                                        break;
                                    }
                                    self.advance(system)?;
                                }
                                self.expect(system, close)?;
                            }
                            self.write(system, b")")?;
                            return Ok(true);
                        }
                        let c = self.instance_for(system, t, types.get(), &token)?;
                        self.cpp_temporary_object_args(system, m, c)?;
                        return Ok(true);
                    }
                    let c = self.template_id(system, t, &token)?;
                    self.cpp_temporary_object_args(system, m, c)?;
                    return Ok(true);
                }
                if has_ctad {
                    self.advance(system)?;
                    let enc = self.cpp.enclosing_template_class(self.cpp.class, t);
                    let c = if enc != NONE {
                        enc
                    } else {
                        self.cpp_ctad_instance(system, t, &token)?
                    };
                    self.cpp_temporary_object_args(system, m, c)?;
                    return Ok(true);
                }
            }
            if class != NONE && self.cpp_cast_ahead(system)? {
                self.cpp_temporary_object(system, m, class)?;
                return Ok(true);
            }
            let bound_idx = self.cpp.bound(self.text());
            if bound_idx != NONE && !self.cpp_cast_ahead(system)? {
                let bind = self.cpp.binding_at(bound_idx);
                let bl = bind.lisp();
                if bl.starts_with(b"(the ") && bl.ends_with(b")") {
                    if let Some(spos) = super::declarations::find(bl, b" (struct ") {
                        let ty_slice = &bl[5..spos];
                        let cls = self.cpp.class(ty_slice);
                        if cls != NONE {
                            let vals_str = &bl[spos + 9..bl.len() - 2];
                            let mut vals = [0i128; 8];
                            let mut vcount = 0usize;
                            let mut vi = 0usize;
                            while vi < vals_str.len() && vcount < 8 {
                                while vi < vals_str.len() && vals_str[vi] == b' ' {
                                    vi += 1;
                                }
                                if vi >= vals_str.len() {
                                    break;
                                }
                                let neg = vals_str[vi] == b'-';
                                if neg {
                                    vi += 1;
                                }
                                let mut num: i128 = 0;
                                while vi < vals_str.len() && vals_str[vi].is_ascii_digit() {
                                    num = num * 10 + (vals_str[vi] - b'0') as i128;
                                    vi += 1;
                                }
                                vals[vcount] = if neg { -num } else { num };
                                vcount += 1;
                            }
                            let mut expr = Line::new();
                            expr.put(b"(make ");
                            expr.put(ty_slice);
                            expr.put(b" {");
                            let mut fi = 0usize;
                            let mut mi = 0usize;
                            while mi < self.cpp.member_count && fi < vcount {
                                let mem = self.cpp.member_at(mi);
                                if mem.class == cls
                                    && mem.role == Role::Field
                                    && mem.instance == NONE
                                {
                                    if fi > 0 {
                                        expr.put(b", ");
                                    }
                                    expr.put(b":");
                                    expr.put(mem.name());
                                    expr.put(b" (the int ");
                                    let mut d = [0u8; 48];
                                    let dn =
                                        cap_common::text::number::signed_wide(vals[fi], &mut d);
                                    expr.put(&d[..dn]);
                                    expr.put(b")");
                                    fi += 1;
                                }
                                mi += 1;
                            }
                            expr.put(b"})");
                            self.cpp_write_line(system, &expr)?;
                            self.advance(system)?;
                            self.operand(m, cls, Reach::Value);
                            return Ok(true);
                        }
                    }
                    let mut sp = bl.len() - 1;
                    while sp > 5 && bl[sp - 1] != b' ' {
                        sp -= 1;
                    }
                    let ty_slice = &bl[5..sp.saturating_sub(1)];
                    let val_slice = &bl[sp..bl.len() - 1];
                    let cls = self.cpp.class(ty_slice);
                    if cls != NONE && ty_slice.ends_with(b"PermissionSet") {
                        let mut expr = Line::new();
                        expr.put(b"(make ");
                        expr.put(ty_slice);
                        expr.put(b" {:rawPermissions (the unsigned ");
                        expr.put(val_slice);
                        expr.put(b")})");
                        self.cpp_write_line(system, &expr)?;
                        self.advance(system)?;
                        self.operand(m, cls, Reach::Value);
                        return Ok(true);
                    }
                }
            }
            if bound_idx != NONE && self.cpp_cast_ahead(system)? {
                self.cpp_functional_cast(system)?;
                return Ok(true);
            }
            let is_class_member = self.cpp.method != NONE && {
                let mut dummy = Line::new();
                self.cpp_member_through(self.text(), &mut dummy).0 != NONE
            };
            if !is_class_member && self.cpp_cast_ahead(system)? {
                let mut ty = [0u8; super::state::TYPE];
                let n = if self.cpp.class != NONE
                    && self.cpp.member_typedef_visible(self.cpp.class, self.text()) != NONE
                {
                    let td = self.cpp.member_typedef_visible(self.cpp.class, self.text());
                    self.cpp.typedef_type(td, &mut ty)
                } else if let super::state::Found::Typedef(td) = found {
                    self.cpp.typedef_type(td, &mut ty)
                } else {
                    let (w, k) = self.cpp_word();
                    ty[..k].copy_from_slice(&w[..k]);
                    k
                };
                self.advance(system)?;
                let dependent = self.cpp.dependent;
                self.cpp_cast_body(system, &ty[..n], dependent)?;
                return Ok(true);
            }
        }
        if self.t.kind != Kind::Identifier && self.t.kind != Kind::TypedefName {
            return Ok(false);
        }
        if self.text().starts_with(b"cxx/") {
            let mut mw = [0u8; super::state::MANGLED];
            let mn = self.text().len().min(super::state::MANGLED);
            mw[..mn].copy_from_slice(&self.text()[..mn]);
            let full = &mw[..mn];
            if self.cpp.instance_by_mangled(full) != NONE {
                self.write(system, full)?;
                self.advance(system)?;
                return Ok(true);
            }
            let fi = self.cpp.function_by_mangled(full);
            if fi != NONE {
                let mut cands = super::state::Candidates::new();
                cands.add(fi);
                self.cpp_function_use(system, m, full, cands, false)?;
                return Ok(true);
            }
        }
        let (w, n) = self.cpp_word();
        let word = &w[..n];
        if word == b"__cheriot_minimum_stack__" {
            self.advance(system)?;
            let mut line = Line::new();
            line.put(b"(the unsigned ");
            line.number(self.cpp.minimum_stack);
            line.put(b")");
            self.cpp_write_line(system, &line)?;
            return Ok(true);
        }
        if word == b"__builtin_LINE"
            || word == b"__builtin_COLUMN"
            || word == b"__builtin_FILE"
            || word == b"__builtin_FUNCTION"
        {
            let tok = self.t;
            let mut op = [0u8; 24];
            let on = word.len().min(24);
            op[..on].copy_from_slice(&word[..on]);
            self.advance(system)?;
            if self.is(b"(") {
                self.advance(system)?;
                self.expect(system, b")")?;
            }
            let mut line = Line::new();
            match &op[..on] {
                b"__builtin_LINE" => {
                    line.put(b"(the int ");
                    line.number(tok.line as u64);
                    line.put(b")");
                }
                b"__builtin_COLUMN" => {
                    line.put(b"(the int ");
                    line.number(tok.column as u64);
                    line.put(b")");
                }
                b"__builtin_FILE" => {
                    line.put(b"\"\"");
                }
                _ => {
                    line.put(b"\"");
                    if self.cpp.method != NONE {
                        let m = self.cpp.member_at(self.cpp.method);
                        line.put(m.name());
                    } else {
                        line.put(b"fn");
                    }
                    line.put(b"\"");
                }
            }
            self.cpp_write_line(system, &line)?;
            return Ok(true);
        }
        if let Some(what) = super::dialect::not_covered(word) {
            return Err(self.cpp_not_covered(what));
        }
        match word {
            b"using" | b"namespace" => {
                return Err(self.cpp_not_covered(b"`using` and namespaces inside a block"));
            }
            b"operator" => {
                self.advance(system)?;
                let mut name = Line::new();
                self.operator_name(system, &mut name)?;
                let found = self.cpp.lookup(name.get(), self.scope.depth);
                if found.count == 0 {
                    return Err(Error::at(
                        b"X006",
                        &self.t,
                        &[b"no `", name.get(), b"` declared"],
                    ));
                }
                return self.cpp_function_found(system, m, name.get(), found);
            }
            b"this" => {
                let mut this = Line::new();
                let c = self.cpp_this(&mut this);
                if c == NONE {
                    return Err(Error::at(
                        b"X006",
                        &self.t,
                        &[b"`this` outside a member function"],
                    ));
                }
                self.write(system, this.get())?;
                self.advance(system)?;
                self.operand(m, c, Reach::Pointer);
                return Ok(true);
            }
            b"true" | b"false" => {
                self.write(system, word)?;
                self.advance(system)?;
                return Ok(true);
            }
            b"nullptr" => {
                self.write(system, b"(cast (ptr void) (the int 0))")?;
                self.advance(system)?;
                return Ok(true);
            }
            b"new" => {
                self.new_expression(system)?;
                return Ok(true);
            }
            b"delete" => {
                self.delete_expression(system)?;
                return Ok(true);
            }
            b"static_cast" | b"reinterpret_cast" | b"const_cast" => {
                self.named_cast(system)?;
                return Ok(true);
            }
            b"dynamic_cast" => {
                self.dynamic_cast_expr(system)?;
                return Ok(true);
            }
            b"typeid" => {
                self.typeid_expr(system)?;
                return Ok(true);
            }
            b"__PRETTY_FUNCTION__" | b"__FUNCTION__" | b"__func__" => {
                self.write(system, b"(pretty-function)")?;
                self.advance(system)?;
                return Ok(true);
            }
            b"throw" => {
                self.cpp_throw_expression(system)?;
                return Ok(true);
            }
            b"noexcept" => {
                self.cpp_noexcept_expression(system)?;
                return Ok(true);
            }
            b"co_await" => {
                self.cpp_co_await_expression(system)?;
                return Ok(true);
            }
            b"co_yield" => {
                self.cpp_co_yield_expression(system)?;
                return Ok(true);
            }
            _ if super::evaluate::is_trait(word) => {
                self.trait_call(system, word)?;
                return Ok(true);
            }
            _ => {}
        }
        let local = self.t.name != NO_NAME && {
            let v = self.cpp.variable(self.t.name, self.scope.depth);
            v != NONE && self.cpp.variables[v].depth > 0
        };
        if !local && self.cpp_scoped_case(system, word)? {
            return Ok(true);
        }
        if !local && self.cpp.class != NONE {
            let mut ec = self.cpp.class;
            let mut esteps = 0usize;
            while ec != NONE && esteps < 8 {
                if self.cpp_class_enumerator(ec, word) {
                    self.cpp_class_constant_write(system, ec, word)?;
                    self.advance(system)?;
                    return Ok(true);
                }
                ec = self.cpp.class_at(ec).outer;
                esteps += 1;
            }
            let mt = self.cpp.member_class_template(self.cpp.class, word);
            if mt != NONE {
                self.cpp_member_class_template_temp(system, m, mt)?;
                return Ok(true);
            }
        }
        if self.t.name != NO_NAME {
            let v = self.cpp.variable(self.t.name, self.scope.depth);
            let spaced = v != NONE && self.cpp.variables[v].depth == 0 && {
                let ns = self.cpp.global_named(word, self.scope.depth);
                ns != NONE && ns != GLOBAL
            };
            let shadowed_by_member =
                v != NONE && self.cpp.method != NONE && self.cpp.variables[v].depth == 0 && {
                    let mut dummy = Line::new();
                    self.cpp_member_through(word, &mut dummy).0 != NONE
                };
            if v != NONE && !spaced && !shadowed_by_member {
                let var = self.cpp.variables[v];
                let mut class = var.class;
                let mut reach = var.reach;
                if var.static_symbol.1 > var.static_symbol.0 {
                    let mut sym = Line::new();
                    self.cpp_get(system, var.static_symbol, &mut sym)?;
                    self.cpp_write_line(system, &sym)?;
                } else if var.reach == Reach::Reference {
                    self.write(system, b"(deref ")?;
                    self.write_token(system)?;
                    self.write(system, b")")?;
                    if var.ty.1 > var.ty.0 {
                        let mut tb = Line::new();
                        if self.cpp_get(system, var.ty, &mut tb).is_ok() {
                            let mut tl = super::lisp::Lisp::new();
                            if let Some(mut root) = tl.read(tb.get()) {
                                if tl.is(root, b"lease") && tl.nth(root, 2) != super::lisp::NIL {
                                    root = tl.nth(root, 2);
                                }
                                let (ac, ar) = self.cpp_reach(&tl, root);
                                if ar == Reach::Array || ar == Reach::Pointer {
                                    reach = ar;
                                    if class == NONE && ac != NONE {
                                        class = ac;
                                    }
                                }
                            }
                        }
                    }
                } else {
                    let mut wrote_enum = false;
                    if let Some(cv) = var.const_val
                        && var.ty.1 > var.ty.0
                    {
                        let mut vty = Line::new();
                        self.cpp_get(system, var.ty, &mut vty)?;
                        if vty.get().starts_with(b"enum.")
                            || self.cpp_enum_tag_from_lisp(vty.get()) != NONE
                        {
                            let mut lit = Line::new();
                            lit.put(b"(the ");
                            lit.put(vty.get());
                            lit.put(b" ");
                            if cv < 0 {
                                lit.put(b"-");
                                lit.number(cv.unsigned_abs() as u64);
                            } else {
                                lit.number(cv as u64);
                            }
                            lit.put(b")");
                            self.cpp_write_line(system, &lit)?;
                            wrote_enum = true;
                        }
                    }
                    if !wrote_enum {
                        self.write_token(system)?;
                    }
                }
                self.advance(system)?;
                self.operand(m, class, reach);
                return Ok(true);
            }
            if v == NONE && self.cpp.variable_floor > 0 {
                let mut g = self.cpp.variable_floor;
                while g > 0 {
                    g -= 1;
                    let var = self.cpp.variables[g];
                    if var.name == self.t.name && var.depth > 0 {
                        if var.static_symbol.1 > var.static_symbol.0 {
                            let mut sym = Line::new();
                            self.cpp_get(system, var.static_symbol, &mut sym)?;
                            self.cpp_write_line(system, &sym)?;
                            self.advance(system)?;
                            self.operand(m, var.class, var.reach);
                            return Ok(true);
                        }
                        if let Some(cv) = var.const_val {
                            let mut lit = Line::new();
                            if cv < 0 {
                                lit.put(b"-");
                                lit.number((-cv) as u64);
                            } else {
                                lit.number(cv as u64);
                            }
                            self.cpp_write_line(system, &lit)?;
                            self.advance(system)?;
                            return Ok(true);
                        }
                        break;
                    }
                }
            }
        }
        if self.cpp.method != NONE {
            let mut this = Line::new();
            let (mut k, mut steps, class) = self.cpp_member_through(word, &mut this);
            if k != NONE {
                self.advance(system)?;
                if self.is(b"<") {
                    let (kt, st) = self.cpp.member_prefer(class, word, true);
                    if kt != NONE {
                        k = kt;
                        steps = st;
                    }
                } else if self.is(b"(") {
                    let (kn, sn) = self.cpp_pick_member_call(system, class, word)?;
                    if kn != NONE {
                        k = kn;
                        steps = sn;
                    }
                }
                let deduced = self.cpp.member_at(k).template != NONE && self.is(b"(");
                let explicit = self.cpp.member_at(k).template != NONE && !deduced;
                let k = if deduced {
                    k
                } else {
                    self.cpp_member_instance_for(system, k, class, this.get())?
                };
                let member = self.cpp.member_at(k);
                if member.role == Role::Field {
                    let mut bpath = [0usize; 8];
                    let mut blen = 0usize;
                    let has_path = member.class != class
                        && self.find_base_path(class, member.class, &mut bpath, &mut blen);
                    let depth = if has_path { blen } else { steps };
                    let mut line = Line::new();
                    let mut i = 0;
                    while i <= depth {
                        line.put(b"(field ");
                        i += 1;
                    }
                    line.put(b"(deref ");
                    line.put(this.get());
                    line.put(b")");
                    if has_path {
                        let mut cur_cls = class;
                        i = 0;
                        while i < blen {
                            let cl = self.cpp.class_at(cur_cls);
                            line.put(b" ");
                            super::support::put_base_field_name(&cl, bpath[i], &mut line);
                            line.put(b")");
                            cur_cls = if cl.base_count > 0 {
                                cl.bases[bpath[i]]
                            } else {
                                cl.base
                            };
                            i += 1;
                        }
                    } else {
                        i = 0;
                        while i < steps {
                            line.put(b" __base)");
                            i += 1;
                        }
                    }
                    line.put(b" ");
                    line.put(word);
                    line.put(b")");
                    if member.field_reach == Reach::Reference || member.capture == b'&' {
                        self.write(system, b"(deref ")?;
                        self.write(system, line.get())?;
                        self.write(system, b")")?;
                        self.operand(m, member.field_class, member.field_reach);
                        return Ok(true);
                    }
                    self.write(system, line.get())?;
                    self.operand(m, member.field_class, member.field_reach);
                    return Ok(true);
                }
                if !self.is(b"(") {
                    if member.static_ {
                        self.cpp.mark_member_used(k);
                        self.write(system, member.mangled())?;
                        return Ok(true);
                    }
                    return Err(self.cpp_not_covered(b"pointers to member functions"));
                }
                if deduced {
                    let mut base_obj = Line::new();
                    if self.cpp.member_at(k).explicit_this {
                        base_obj.put(this.get());
                    } else {
                        let mut i = 0;
                        while i < steps {
                            base_obj.put(b"(addr-of (field (deref ");
                            i += 1;
                        }
                        base_obj.put(this.get());
                        i = 0;
                        while i < steps {
                            base_obj.put(b") __base))");
                            i += 1;
                        }
                    }
                    self.generic_call(system, m, &base_obj, k, class)?;
                    return Ok(true);
                }
                let (kt_fb, st_fb) = if !explicit && !self.cpp.generic && !self.cpp.dependent {
                    self.cpp.member_prefer(class, word, true)
                } else {
                    (NONE, 0)
                };
                if kt_fb != NONE && self.cpp.member_at(kt_fb).template != NONE {
                    let hoisted_mark = self.hoisted.length();
                    let args_range = self.cpp_record_paren_args(system)?;
                    let replay_depth = self.cpp_replay(
                        system,
                        args_range.start,
                        args_range.end,
                        self.cpp.instance,
                    )?;
                    let (fulls, temps) = (self.cpp.full_count, self.cpp.temp_count);
                    let (direct, arguments) = (self.cpp.direct, self.cpp.arguments);
                    let scope_depth = self.scope.depth;
                    match self.member_call(system, m, &this, class, steps, k, true) {
                        Ok(()) => {}
                        Err(e) if e.code == b"X005" || e.code == b"X006" => {
                            self.out.truncate(m);
                            self.hoisted.truncate(hoisted_mark);
                            self.cpp.full_count = fulls;
                            self.cpp.temp_count = temps;
                            self.cpp.direct = direct;
                            self.cpp.arguments = arguments;
                            while self.scope.depth > scope_depth {
                                let _ = self.scope.leave(system);
                            }
                            self.cpp_abandon(system, replay_depth)?;
                            self.cpp_replay(
                                system,
                                args_range.start,
                                args_range.end,
                                self.cpp.instance,
                            )?;
                            let mut base_obj = Line::new();
                            if self.cpp.member_at(kt_fb).explicit_this {
                                base_obj.put(this.get());
                            } else {
                                let mut i = 0;
                                while i < st_fb {
                                    base_obj.put(b"(addr-of (field (deref ");
                                    i += 1;
                                }
                                base_obj.put(this.get());
                                i = 0;
                                while i < st_fb {
                                    base_obj.put(b") __base))");
                                    i += 1;
                                }
                            }
                            self.generic_call(system, m, &base_obj, kt_fb, class)?;
                            return Ok(true);
                        }
                        Err(e) => {
                            return Err(e);
                        }
                    }
                } else {
                    self.member_call(system, m, &this, class, steps, k, true)?;
                }
                if explicit {
                    self.wrap(system, m, super::templates::EXPLICIT_ARGS)?;
                    if self.cpp.operand.at == m {
                        self.cpp.operand.end = self.mark();
                    }
                }
                return Ok(true);
            }
            let mc = self.cpp.member_at(self.cpp.method).class;
            if !local && mc != NONE && self.cpp.member_left_out(mc, word) {
                return Err(Error::at(
                    b"X005",
                    &self.t,
                    &[b"a use of `", word, b"`, a member left out as not covered (W017), is not in the covered C++ subset"],
                ));
            }
        }
        if self.cpp.class != NONE {
            let mut esm = NONE;
            if self.cpp.method == NONE {
                let (k, _) = self.cpp.member(self.cpp.class, word);
                if k != NONE
                    && self.cpp.member_at(k).static_
                    && self.cpp.member_at(k).template == NONE
                {
                    esm = k;
                }
            }
            if esm == NONE {
                esm = self.cpp.enclosing_static_member(self.cpp.class, word);
            }
            if esm != NONE {
                self.advance(system)?;
                if self.is(b"(") {
                    self.static_member_call(system, m, esm)?;
                    return Ok(true);
                }
                self.cpp.mark_member_used(esm);
                let sym = self.cpp.member_at(esm);
                self.write(system, sym.mangled())?;
                return Ok(true);
            }
            let st = self.cpp.static_member_template(self.cpp.class, word);
            if st != NONE {
                self.template_call(system, st)?;
                return Ok(true);
            }
        }
        let ns = self.cpp.global_named(word, self.scope.depth);
        if ns != NONE {
            let index = self.pp.intern(system, word)?;
            let v = self.cpp.variable(index, self.scope.depth);
            if v == NONE || self.cpp.variables[v].depth == 0 {
                let mut line = Line::new();
                if self.cpp.enumerator(ns, word) {
                    self.cpp_put_item(ns, word, &mut line);
                } else {
                    self.cpp_put_variable(ns, word, &mut line);
                }
                self.cpp_write_line(system, &line)?;
                self.advance(system)?;
                if v != NONE {
                    let var = self.cpp.variables[v];
                    self.operand(m, var.class, var.reach);
                }
                return Ok(true);
            }
        }
        let c = self.cpp.concept(word);
        if c != NONE {
            self.concept_id(system, c)?;
            return Ok(true);
        }
        let v = self.cpp.variable_template(word);
        if v != NONE {
            self.variable_id(system, v)?;
            return Ok(true);
        }
        if self.scope.depth > 0 {
            let index = self.pp.intern(system, word)?;
            let local = self.cpp.local_fn(index, self.scope.depth);
            if local.count > 0 {
                self.cpp_function_use(system, m, word, local, false)?;
                return Ok(true);
            }
        }
        let t_scope = self.cpp.template_in_scope(word);
        let mut prefer_concrete = false;
        if t_scope != NONE {
            let has_concrete = self.cpp.lookup(word, self.scope.depth).count > 0
                || self.cpp.c_fn_sig(word).is_some();
            if has_concrete {
                let peek_start = self.cpp_record(system)?;
                self.advance(system)?;
                if self.is(b"(") {
                    self.advance(system)?;
                    let mut argc = 0usize;
                    if !self.is(b")") {
                        argc = 1;
                        let mut pdepth = 0u32;
                        while self.t.kind != Kind::End {
                            if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                                pdepth += 1;
                            } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                                if pdepth == 0 {
                                    break;
                                }
                                pdepth -= 1;
                            } else if pdepth == 0 && self.is(b",") {
                                argc += 1;
                            }
                            self.advance(system)?;
                        }
                    }
                    let peek_r = self.cpp_range(peek_start);
                    self.cpp_replay(system, peek_r.start, peek_r.end, NONE)?;
                    if !self.cpp_template_accepts_argc(system, t_scope, argc)? {
                        prefer_concrete = true;
                    }
                } else {
                    let peek_r = self.cpp_range(peek_start);
                    self.cpp_replay(system, peek_r.start, peek_r.end, NONE)?;
                }
            }
            if !prefer_concrete {
                self.cpp_poisoned(word)?;
                self.template_call(system, t_scope)?;
                return Ok(true);
            }
        }
        let t_any = self.cpp.template(word);
        if t_any != NONE && !prefer_concrete {
            let start = self.cpp_record(system)?;
            self.advance(system)?;
            let is_lt = self.is(b"<");
            let r = self.cpp_range(start);
            self.cpp_replay(system, r.start, r.end, NONE)?;
            if is_lt {
                self.cpp_poisoned(word)?;
                self.template_call(system, t_any)?;
                return Ok(true);
            }
        }
        let found = self.cpp.lookup(word, self.scope.depth);
        if found.count > 0 {
            let mut local_concrete = false;
            let mut fi = 0;
            while fi < found.count {
                if self.cpp.function_at(found.found[fi]).namespace == self.cpp.namespace {
                    local_concrete = true;
                    break;
                }
                fi += 1;
            }
            if !local_concrete {
                self.cpp_poisoned(word)?;
            }
            self.cpp_function_use(system, m, word, found, true)?;
            return Ok(true);
        }
        if !prefer_concrete {
            let t = self.cpp.template(word);
            if t != NONE {
                self.cpp_poisoned(word)?;
                self.template_call(system, t)?;
                return Ok(true);
            }
        }
        if word.starts_with(b"cxx/") {
            if self.cpp.instance_by_mangled(word) != NONE {
                self.write(system, word)?;
                self.advance(system)?;
                return Ok(true);
            }
            let fi = self.cpp.function_by_mangled(word);
            if fi != NONE {
                let mut cands = super::state::Candidates::new();
                cands.add(fi);
                self.cpp_function_use(system, m, word, cands, false)?;
                return Ok(true);
            }
        }
        if self.cpp.function(word) != NONE || self.cpp.c_fn_sig(word).is_some() {
            if !prefer_concrete {
                self.cpp_poisoned(word)?;
            }
            self.cpp_function_use(system, m, word, found, true)?;
            return Ok(true);
        }
        Ok(false)
    }

    pub(crate) fn cpp_reanchor_operand(&mut self, m: u64) {
        let o = self.cpp.operand;
        if o.class != NONE && o.at != u64::MAX && o.at >= m && o.end <= self.mark() {
            self.operand(m, o.class, o.reach);
        }
    }

    fn cpp_record_paren_args(
        &mut self,
        system: &mut System,
    ) -> Result<super::state::Range, Error> {
        let save = self.cpp_record(system)?;
        let mut depth = 0u32;
        while self.t.kind != Kind::End {
            if self.is(b"(") {
                depth += 1;
            } else if self.is(b")") {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    self.advance(system)?;
                    break;
                }
            }
            self.advance(system)?;
        }
        Ok(self.cpp_range(save))
    }

    pub(crate) fn cpp_reference_result(
        &mut self,
        system: &mut System,
        m: u64,
        signature: (u64, u64),
    ) -> Result<(), Error> {
        let mut sig = Line::new();
        self.cpp_get(system, signature, &mut sig)?;
        let mut l = super::lisp::Lisp::new();
        let form = match l.read(sig.get()) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let params = super::classes::fn_parameters(&l, form);
        let result = if params == super::lisp::NIL {
            super::lisp::NIL
        } else {
            l.next(params)
        };
        if result == super::lisp::NIL {
            return Ok(());
        }
        self.cpp_lease_result(system, m, l.bytes(result))
    }

    pub(crate) fn cpp_scope_ahead(&mut self, system: &mut System, c: usize) -> Result<bool, Error> {
        let start = self.cpp_record(system)?;
        let found = self.cpp_enumerator_ahead(system, c);
        let r = self.cpp_range(start);
        self.cpp_replay(system, r.start, r.end, NONE)?;
        found
    }

    fn cpp_sig_param_count(
        &mut self,
        system: &mut System,
        sig: (u64, u64),
    ) -> Result<usize, Error> {
        if sig.1 <= sig.0 {
            return Ok(usize::MAX);
        }
        let mut line = Line::new();
        self.cpp_get(system, sig, &mut line)?;
        let mut l = super::lisp::Lisp::new();
        let form = match l.read(line.get()) {
            Some(f) => f,
            None => return Ok(usize::MAX),
        };
        let params = super::classes::fn_parameters(&l, form);
        if params == super::lisp::NIL {
            return Ok(usize::MAX);
        }
        let mut count = 0usize;
        let mut p = l.first(params);
        if p != super::lisp::NIL && l.bytes(p) == b"this" {
            p = super::lisp::parameter(&l, p).1;
        }
        while p != super::lisp::NIL {
            count += 1;
            p = super::lisp::parameter(&l, p).1;
        }
        Ok(count)
    }

    pub(crate) fn cpp_static_member(&self, c: usize, name: &[u8]) -> usize {
        let h = super::state::name_hash(name);
        let mut cur = c;
        let mut steps = 0usize;
        while cur != NONE && steps < 16 {
            let c16 = super::state::idx_u16(cur);
            let mut i = 0;
            while i < self.cpp.member_count {
                if i < super::state::HASH_CAP
                    && (self.cpp.member_class[i] != c16 || self.cpp.member_hashes[i] != h)
                {
                    i += 1;
                    continue;
                }
                let k = self.cpp.member_at(i);
                if k.class == cur && k.static_ && k.name() == name {
                    return i;
                }
                i += 1;
            }
            cur = self.cpp.class_at(cur).base;
            steps += 1;
        }
        NONE
    }

    fn cpp_subscript_operator(&mut self, system: &mut System, m: u64) -> Result<bool, Error> {
        let o = self.cpp.operand;
        if o.at != m || o.end != self.mark() || o.class == NONE {
            return Ok(false);
        }
        if o.reach == Reach::Array || o.reach == Reach::Pointer {
            self.advance(system)?;
            self.wrap(system, m, b"(index ")?;
            self.write(system, b" ")?;
            self.expression(system)?;
            self.expect(system, b"]")?;
            self.write(system, b")")?;
            self.operand(m, o.class, Reach::Value);
            return Ok(true);
        }
        if o.reach != Reach::Value && o.reach != Reach::Reference {
            return Ok(false);
        }
        let (k, steps) = self.cpp.member(o.class, b"operator[]");
        if k == NONE || self.cpp.member_at(k).role != Role::Method {
            let end = self.mark();
            if self.cpp_implicit_pointer_conversion(system, o.class, m, end)? {
                self.advance(system)?;
                self.wrap(system, m, b"(index ")?;
                self.write(system, b" ")?;
                self.expression(system)?;
                self.expect(system, b"]")?;
                self.write(system, b")")?;
                self.cpp.operand.at = u64::MAX;
                return Ok(true);
            }
            return Ok(false);
        }
        let mut k = k;
        if self.cpp.member_at(k).template != NONE {
            let m0 = self.cpp.member_at(k);
            let at = self.t;
            let mut types = Line::new();
            let saved_class = self.cpp.class;
            self.cpp.class = m0.class;
            let def_res = self.cpp_defaults(system, m0.template, 0, &mut types, &at);
            self.cpp.class = saved_class;
            if let Ok(row) = def_res {
                if self.cpp.instance_count == row + 1 {
                    self.cpp.instance_count = row;
                }
                k = self.cpp_member_instance_of(system, k, &types, &at)?;
            }
        }
        let member = self.cpp.member_at(k);
        self.cpp.mark_member_used(k);
        let mut object = Line::new();
        let mut i = 0;
        while i < steps {
            object.put(b"(addr-of (field (deref ");
            i += 1;
        }
        object.put(b"(addr-of ");
        let end = self.mark();
        self.cpp_copy(system, m, end, &mut object)?;
        object.put(b")");
        i = 0;
        while i < steps {
            object.put(b") __base))");
            i += 1;
        }
        let mut head = Line::new();
        head.put(b"(call ");
        self.cpp_member_callee(system, k, &mut head)?;
        head.put(b" ");
        head.put(object.get());
        if head.overflow {
            return Err(self.cpp_long());
        }
        self.out.truncate(m);
        self.write(system, head.get())?;
        self.advance(system)?;
        let mut arg_idx = 0u32;
        if !self.is(b"]") {
            loop {
                self.write(system, b" ")?;
                let a = self.mark();
                self.assignment_expression(system)?;
                if arg_idx < 32 && member.references & (1 << arg_idx) != 0 {
                    self.wrap(
                        system,
                        a,
                        if member.reads & (1 << arg_idx) != 0 {
                            b"(borrow "
                        } else {
                            b"(borrow-mut "
                        },
                    )?;
                    self.write(system, b")")?;
                }
                arg_idx += 1;
                if !self.is(b",") {
                    break;
                }
                self.advance(system)?;
            }
        }
        self.expect(system, b"]")?;
        self.write(system, b")")?;
        self.cpp.operand.at = u64::MAX;
        self.cpp_reference_result(system, m, member.signature)?;
        Ok(true)
    }

    fn cpp_template_accepts_argc(
        &mut self,
        system: &mut System,
        t: usize,
        argc: usize,
    ) -> Result<bool, Error> {
        let base = self.cpp.template_at(t);
        let ns = base.namespace;
        let mut tname = [0u8; super::state::NAME];
        let tlen = base.length;
        tname[..tlen].copy_from_slice(base.name());
        let h = super::state::name_hash(&tname[..tlen]);
        let mut ti = 0;
        while ti < self.cpp.template_count {
            if ti < super::state::HASH_CAP && self.cpp.template_hashes[ti] != h {
                ti += 1;
                continue;
            }
            let cand = self.cpp.template_at(ti);
            if cand.class
                || cand.concept
                || cand.variable
                || cand.owner != NONE
                || cand.member_of != NONE
                || cand.specialises != NONE
                || cand.expanded_from != NONE
                || cand.namespace != ns
                || cand.name() != &tname[..tlen]
            {
                ti += 1;
                continue;
            }
            if cand.pack != NONE {
                return Ok(true);
            }
            let depth = self.cpp_replay(system, cand.tokens.start, cand.tokens.end, NONE)?;
            let mut max_p = 0usize;
            let mut min_p = 0usize;
            let mut found_params = false;
            let mut saw_name = false;
            let mut bdepth = 0u32;
            while self.t.kind != Kind::End && self.cpp.frame_count > depth {
                if self.is(b"{") || self.is(b";") {
                    break;
                }
                if bdepth == 0 && saw_name && self.is(b"(") {
                    self.advance(system)?;
                    found_params = true;
                    if !self.is(b")") {
                        let mut pdepth = 0u32;
                        let mut cur_has_default = false;
                        max_p = 1;
                        while self.t.kind != Kind::End && self.cpp.frame_count > depth {
                            if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                                pdepth += 1;
                            } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                                if pdepth == 0 {
                                    break;
                                }
                                pdepth -= 1;
                            } else if pdepth == 0 && self.is(b"=") {
                                cur_has_default = true;
                            } else if pdepth == 0 && self.is(b",") {
                                if !cur_has_default {
                                    min_p += 1;
                                }
                                cur_has_default = false;
                                max_p += 1;
                            }
                            self.advance(system)?;
                        }
                        if !cur_has_default {
                            min_p += 1;
                        }
                    }
                    break;
                }
                if self.is(b"(") || self.is(b"[") {
                    bdepth += 1;
                } else if self.is(b")") || self.is(b"]") {
                    bdepth = bdepth.saturating_sub(1);
                } else if bdepth == 0
                    && self.t.kind != Kind::Punctuator
                    && self.text() == &tname[..tlen]
                {
                    saw_name = true;
                }
                self.advance(system)?;
            }
            if self.cpp.frame_count > depth {
                self.cpp_abandon(system, depth)?;
            }
            if !found_params || (argc >= min_p && argc <= max_p) {
                return Ok(true);
            }
            ti += 1;
        }
        Ok(false)
    }

    pub(crate) fn cpp_unary(&mut self, m: u64, inner: u64, star: bool) {
        let o = self.cpp.operand;
        if o.at != inner || o.class == NONE || o.end + 1 != self.mark() {
            return;
        }
        let reach = match (star, o.reach) {
            (true, Reach::Pointer) | (true, Reach::Own) => Reach::Value,
            (false, Reach::Value) | (false, Reach::Reference) => Reach::Pointer,
            _ => return,
        };
        self.operand(m, o.class, reach);
    }

    pub(crate) fn dynamic_cast_expr(&mut self, system: &mut System) -> Result<(), Error> {
        if self.no_rtti {
            return Err(Error::at(
                b"X005",
                &self.t,
                &[b"RTTI is disabled by `-fno-rtti`"],
            ));
        }
        let m = self.mark();
        self.advance(system)?;
        self.expect(system, b"<")?;
        self.write(system, b"(cast.dynamic ")?;
        let tm = self.mark();
        self.type_name(system)?;
        let mut ty = Line::new();
        self.cpp_copy(system, tm, self.mark(), &mut ty)?;
        self.close_angle(system)?;
        self.expect(system, b"(")?;
        self.write(system, b" ")?;
        self.expression(system)?;
        self.expect(system, b")")?;
        self.write(system, b")")?;
        let mut l = super::lisp::Lisp::new();
        if let Some(node) = l.read(ty.get()) {
            let (c, r) = self.cpp_reach(&l, node);
            if c != NONE {
                self.operand(m, c, r);
            }
        }
        Ok(())
    }

    pub(crate) fn find_base_path(
        &self,
        derived: usize,
        target: usize,
        path: &mut [usize; 8],
        len: &mut usize,
    ) -> bool {
        if *len >= 8 {
            return false;
        }
        let cl = self.cpp.class_at(derived);
        if cl.base_count > 0 {
            let mut i = 0usize;
            while i < cl.base_count {
                let b = cl.bases[i];
                let slot = *len;
                path[slot] = i;
                *len = slot + 1;
                if b == target || self.find_base_path(b, target, path, len) {
                    return true;
                }
                *len = slot;
                i += 1;
            }
        } else if cl.base != NONE {
            let b = cl.base;
            let slot = *len;
            path[slot] = 0;
            *len = slot + 1;
            if b == target || self.find_base_path(b, target, path, len) {
                return true;
            }
            *len = slot;
        }
        false
    }

    fn member_call(
        &mut self,
        system: &mut System,
        m: u64,
        this: &Line,
        c: usize,
        steps: usize,
        k: usize,
        dispatch: bool,
    ) -> Result<(), Error> {
        let member = self.cpp.member_at(k);
        if member.static_ {
            return self.static_member_call(system, m, k);
        }
        self.cpp.mark_member_used(k);
        let dispatch = dispatch
            && !(member.final_ && !member.pure)
            && !(self.cpp.class_at(c).final_ && !member.pure);
        self.advance(system)?;
        self.out.truncate(m);
        let steps = if member.explicit_this { 0 } else { steps };
        let mut bpath = [0usize; 8];
        let mut blen = 0usize;
        let has_path = steps > 0
            && member.class != c
            && self.find_base_path(c, member.class, &mut bpath, &mut blen);
        let depth = if has_path { blen } else { steps };
        let mut object = Line::new();
        let mut i = 0;
        while i < depth {
            object.put(b"(addr-of (field (deref ");
            i += 1;
        }
        let simple = !contains(this.get(), b' ');
        let mut temporary = Line::new();
        if dispatch && member.virtual_ && !simple {
            self.cpp_temporary(b"__cap_this.", &mut temporary);
            object.put(temporary.get());
        } else {
            object.put(this.get());
        }
        if has_path {
            let mut cur_cls = c;
            i = 0;
            while i < blen {
                let cl = self.cpp.class_at(cur_cls);
                object.put(b") ");
                super::support::put_base_field_name(&cl, bpath[i], &mut object);
                object.put(b"))");
                cur_cls = if cl.base_count > 0 {
                    cl.bases[bpath[i]]
                } else {
                    cl.base
                };
                i += 1;
            }
        } else {
            i = 0;
            while i < steps {
                object.put(b") __base))");
                i += 1;
            }
        }
        let mut line = Line::new();
        let mut classes = member.classes;
        let mut callee = (0u64, 0u64);
        let mut vslot = (0u64, 0u64);
        if dispatch && member.virtual_ {
            if !simple {
                line.put(b"(begin (local ");
                line.put(temporary.get());
                line.put(b" ");
                self.member_this(c, k, &mut line);
                line.put(b" ");
                line.put(this.get());
                line.put(b") ");
            }
            line.put(b"(call (field (deref ");
            self.vtable_of(&object, member.class, &mut line);
            line.put(b") ");
            vslot.0 = line.length as u64;
            self.slot_name(k, &mut line);
            vslot.1 = line.length as u64;
            line.put(b") ");
        } else if self.cpp_overloads_differ(system, k)? {
            return self.cpp_chosen_member_call(system, m, k, &object);
        } else {
            line.put(b"(call ");
            callee.0 = line.length as u64;
            classes = self.cpp_member_callee(system, k, &mut line)?;
            callee.1 = line.length as u64;
            line.put(b" ");
        }
        line.put(object.get());
        if line.overflow {
            return Err(self.cpp_long());
        }
        self.write(system, line.get())?;
        let mut seen = [NONE; PARAMS];
        self.cpp.noting_arguments = true;
        let (arg_refs, arg_reads, arg_classes) = if member.explicit_this {
            let mut shifted = [NO_PARAM; PARAMS];
            let mut ci = 0;
            while ci + 1 < PARAMS {
                shifted[ci] = classes[ci + 1];
                ci += 1;
            }
            (member.references >> 1, member.reads >> 1, shifted)
        } else {
            (member.references, member.reads, classes)
        };
        let n = self.cpp_arguments(system, arg_refs, arg_reads, &arg_classes, &mut seen)?;
        let bounds = self.cpp.argument_bounds;
        let count = self.cpp.argument_count;
        let mark_before = self.mark();
        let mut receiver_const = self.cpp.method != NONE
            && self.cpp.member_at(self.cpp.method).constant
            && (object.get() == b"this"
                || super::declarations::find(object.get(), b"(deref this)").is_some());
        if !receiver_const && object.get().starts_with(b"(addr-of ") && object.get().ends_with(b")")
        {
            let mut inner = &object.get()[9..object.get().len() - 1];
            if inner.starts_with(b"(deref ") && inner.ends_with(b")") {
                inner = &inner[7..inner.len() - 1];
            }
            if let Ok(vid) = self.pp.intern(system, inner) {
                let vi = self.cpp.variable(vid, self.scope.depth);
                if vi != NONE && self.cpp.variables[vi].ty.1 > self.cpp.variables[vi].ty.0 {
                    let mut vty = Line::new();
                    if self
                        .cpp_get(system, self.cpp.variables[vi].ty, &mut vty)
                        .is_ok()
                    {
                        let s = vty.get();
                        if s.starts_with(b"(const ")
                            || s.starts_with(b"(lease read ")
                            || s.starts_with(b"(ptr (const ")
                        {
                            receiver_const = true;
                        }
                    }
                }
            }
        }
        let chosen = if vslot.1 > vslot.0 && self.cpp.overloads(k).count > 1 {
            let ch = self.cpp_chosen_overload_with_const(system, k, receiver_const)?;
            if ch != NONE && ch != k {
                let mut sname = Line::new();
                self.slot_name(ch, &mut sname);
                self.out.remove(system, m + vslot.0, m + vslot.1)?;
                self.out.insert(system, m + vslot.0, sname.get())?;
                ch
            } else {
                k
            }
        } else {
            self.cpp_name_chosen_with_const(
                system,
                k,
                (m + callee.0, m + callee.1),
                receiver_const,
            )?
        };
        let shift = self.mark() as i64 - mark_before as i64;
        let chosen_member = self.cpp.member_at(chosen);
        if chosen_member.deleted {
            return Err(Error::at(
                b"X006",
                &self.t,
                &[
                    b"call to deleted or constrained-out member function `",
                    chosen_member.name(),
                    b"`",
                ],
            ));
        }
        let mut ai = if n < count { n } else { count };
        if ai > PARAMS {
            ai = PARAMS;
        }
        while ai > 0 {
            ai -= 1;
            if seen[ai] != NONE
                && (chosen_member.classes[ai] == NO_PARAM
                    || (chosen_member.classes[ai] & 0x00ff_ffff) as usize != seen[ai])
                && bounds[ai].1 > bounds[ai].0
            {
                let a0 = (bounds[ai].0 as i64 + shift) as u64;
                let a1 = (bounds[ai].1 as i64 + shift) as u64;
                let mut converted = false;
                if chosen_member.classes[ai] != NO_PARAM {
                    let target = (chosen_member.classes[ai] & 0x00ff_ffff) as usize;
                    converted = self.cpp_implicit_convert_to(system, seen[ai], target, a0, a1)?;
                }
                if !converted {
                    let _ = self.cpp_implicit_conversion(system, seen[ai], a0, a1)?;
                }
            }
        }
        let signature = self.cpp.member_at(chosen).signature;
        let mut defaults = self.cpp_defaults_after(system, signature, n)?;
        if defaults == 0 {
            let found = self.cpp.overloads(k);
            let mut any_exact = false;
            let mut oi = 0;
            while oi < found.count {
                let o = self.cpp.member_at(found.found[oi]);
                if !o.deleted && self.cpp_sig_param_count(system, o.signature)? == n {
                    any_exact = true;
                    break;
                }
                oi += 1;
            }
            if !any_exact {
                oi = 0;
                while oi < found.count {
                    let o = self.cpp.member_at(found.found[oi]);
                    if !o.deleted && found.found[oi] != chosen {
                        let d = self.cpp_defaults_after(system, o.signature, n)?;
                        if d > 0 {
                            defaults = d;
                            break;
                        }
                    }
                    oi += 1;
                }
            }
        }
        self.write(system, b")")?;
        if dispatch && member.virtual_ && !simple {
            self.write(system, b")")?;
        }
        self.cpp_mark_defaults(system, m, defaults)?;
        let mut signature = signature;
        if signature.1 > signature.0 && !self.cpp.dependent {
            let mut sig_line = Line::new();
            self.cpp_get(system, signature, &mut sig_line)?;
            if super::declarations::find(sig_line.get(), b"__auto_type").is_some() {
                let cm = self.cpp.member_at(chosen);
                if !cm.written && cm.body.1 > cm.body.0 {
                    let h0 = self.hoisted.length();
                    let w0 = self.cpp.written_log_count;
                    self.cpp.mark_member_written(chosen);
                    let ok = self.write_closure(system, cm.class, chosen).is_ok();
                    if !ok {
                        let mut wj = self.cpp.written_log_count;
                        while wj > w0 {
                            wj -= 1;
                            let mi = self.cpp.written_members[wj] as usize;
                            let mut m_reset = self.cpp.member_at(mi);
                            m_reset.written = false;
                            self.cpp.set_member(mi, &m_reset);
                        }
                        self.cpp.written_log_count = w0;
                        self.hoisted.truncate(h0);
                    }
                    if ok {
                        signature = self.cpp.member_at(chosen).signature;
                    }
                }
            }
        }
        self.cpp_reference_result(system, m, signature)?;
        Ok(())
    }

    pub(crate) fn operand(&mut self, at: u64, class: usize, reach: Reach) {
        self.cpp.operand = Operand {
            at,
            end: self.mark(),
            class,
            reach,
        };
    }

    pub(crate) fn runtime_declarations(&mut self, system: &mut System) -> Result<(), Error> {
        if self.cpp.runtime {
            return Ok(());
        }
        self.cpp.runtime = true;
        let new_sym: &[u8] = if self.long64 {
            b"cxx/_Znwm"
        } else {
            b"cxx/_Znwj"
        };
        let new_arr_sym: &[u8] = if self.long64 {
            b"cxx/_Znam"
        } else {
            b"cxx/_Znaj"
        };
        let mut has_new = false;
        let mut has_new_arr = false;
        let mut has_del = false;
        let mut fi = 0usize;
        while fi < self.cpp.function_count {
            let f = self.cpp.function_at(fi);
            let m = f.mangled();
            if m == new_sym {
                has_new = true;
            } else if m == new_arr_sym {
                has_new_arr = true;
            } else if m == b"cxx/_ZdlPv" {
                has_del = true;
            }
            if has_new && has_new_arr && has_del {
                break;
            }
            fi += 1;
        }
        if !has_new {
            let new: &[u8] = if self.long64 {
                b"(declare cxx/_Znwm [size unsigned-long] (ptr void))\n"
            } else {
                b"(declare cxx/_Znwj [size unsigned] (ptr void))\n"
            };
            self.hoisted.add(system, new)?;
        }
        if !has_new_arr {
            let new_arr: &[u8] = if self.long64 {
                b"(declare cxx/_Znam [size unsigned-long] (ptr void))\n"
            } else {
                b"(declare cxx/_Znaj [size unsigned] (ptr void))\n"
            };
            self.hoisted.add(system, new_arr)?;
        }
        if !has_del {
            self.hoisted
                .add(system, b"(declare cxx/_ZdlPv [p (ptr void)] void)\n")?;
        }
        Ok(())
    }

    pub(crate) fn static_member_call(
        &mut self,
        system: &mut System,
        m: u64,
        k: usize,
    ) -> Result<(), Error> {
        let mut k = k;
        if self.cpp.member_at(k).template != NONE {
            let m0 = self.cpp.member_at(k);
            let at = self.t;
            let mut types = Line::new();
            let saved_class = self.cpp.class;
            self.cpp.class = m0.class;
            let def_res = self.cpp_defaults(system, m0.template, 0, &mut types, &at);
            self.cpp.class = saved_class;
            if let Ok(row) = def_res {
                if self.cpp.instance_count == row + 1 {
                    self.cpp.instance_count = row;
                }
                k = self.cpp_member_instance_of(system, k, &types, &at)?;
            }
        }
        let member = self.cpp.member_at(k);
        self.cpp.mark_member_used(k);
        self.advance(system)?;
        self.out.truncate(m);
        if self.cpp_overloads_differ(system, k)? {
            let empty = Line::new();
            return self.cpp_chosen_member_call(system, m, k, &empty);
        }
        let mut line = Line::new();
        line.put(b"(call ");
        let callee_start = line.length as u64;
        let classes = self.cpp_member_callee(system, k, &mut line)?;
        let callee_end = line.length as u64;
        if line.overflow {
            return Err(self.cpp_long());
        }
        self.write(system, line.get())?;
        let mut seen = [NONE; PARAMS];
        self.cpp.noting_arguments = true;
        let (arg_refs, arg_reads, arg_classes) = if member.explicit_this {
            let mut shifted = [NO_PARAM; PARAMS];
            let mut ci = 0;
            while ci + 1 < PARAMS {
                shifted[ci] = classes[ci + 1];
                ci += 1;
            }
            (member.references >> 1, member.reads >> 1, shifted)
        } else {
            (member.references, member.reads, classes)
        };
        let n = self.cpp_arguments(system, arg_refs, arg_reads, &arg_classes, &mut seen)?;
        let bounds = self.cpp.argument_bounds;
        let count = self.cpp.argument_count;
        let mark_before = self.mark();
        let this_const = self.cpp.method != NONE && self.cpp.member_at(self.cpp.method).constant;
        let chosen = self.cpp_name_chosen_with_const(
            system,
            k,
            (m + callee_start, m + callee_end),
            this_const,
        )?;
        let shift = self.mark() as i64 - mark_before as i64;
        let chosen_member = self.cpp.member_at(chosen);
        if chosen_member.deleted {
            return Err(Error::at(
                b"X006",
                &self.t,
                &[
                    b"call to deleted or constrained-out member function `",
                    chosen_member.name(),
                    b"`",
                ],
            ));
        }
        let mut ai = if n < count { n } else { count };
        if ai > PARAMS {
            ai = PARAMS;
        }
        while ai > 0 {
            ai -= 1;
            if seen[ai] != NONE
                && (chosen_member.classes[ai] == NO_PARAM
                    || (chosen_member.classes[ai] & 0x00ff_ffff) as usize != seen[ai])
                && bounds[ai].1 > bounds[ai].0
            {
                let a0 = (bounds[ai].0 as i64 + shift) as u64;
                let a1 = (bounds[ai].1 as i64 + shift) as u64;
                let mut converted = false;
                if chosen_member.classes[ai] != NO_PARAM {
                    let target = (chosen_member.classes[ai] & 0x00ff_ffff) as usize;
                    converted = self.cpp_implicit_convert_to(system, seen[ai], target, a0, a1)?;
                }
                if !converted {
                    let _ = self.cpp_implicit_conversion(system, seen[ai], a0, a1)?;
                }
            }
        }
        let signature = chosen_member.signature;
        let defaults = self.cpp_defaults_after(system, signature, n)?;
        self.write(system, b")")?;
        self.cpp_mark_defaults(system, m, defaults)?;
        self.cpp_reference_result(system, m, signature)
    }

    pub(crate) fn typeid_expr(&mut self, system: &mut System) -> Result<(), Error> {
        if self.no_rtti {
            return Err(Error::at(
                b"X005",
                &self.t,
                &[b"RTTI is disabled by `-fno-rtti`"],
            ));
        }
        self.advance(system)?;
        self.expect(system, b"(")?;
        self.write(system, b"(typeid ")?;
        if self.starts_type_ahead(system)? {
            self.type_name(system)?;
        } else {
            self.expression(system)?;
        }
        self.expect(system, b")")?;
        self.write(system, b")")
    }

    fn unique_member(&mut self, system: &mut System, m: u64, name: &[u8]) -> Result<bool, Error> {
        if name != b"get" {
            return Err(Error::at(
                b"X005",
                &self.t,
                &[
                    b"`std::unique_ptr::",
                    name,
                    b"` is not in the covered C++ subset (specification section 11.4)",
                ],
            ));
        }
        self.advance(system)?;
        self.expect(system, b"(")?;
        self.expect(system, b")")?;
        self.wrap(system, m, b"(addr-of (deref ")?;
        self.write(system, b"))")?;
        Ok(true)
    }

    pub(crate) fn vtable_of(&self, object: &Line, c: usize, line: &mut Line) {
        let mut root = c;
        let mut steps = 0usize;
        let mut path_cls = [0usize; 8];
        while !self.cpp.class_at(root).vptr && self.cpp.class_at(root).base != NONE && steps < 8 {
            path_cls[steps] = root;
            root = self.cpp.class_at(root).base;
            steps += 1;
        }
        if root != c {
            line.put(b"(cast (ptr vtable.");
            line.put(self.cpp.class_at(c).lisp());
            line.put(b") ");
        }
        let mut k = 0;
        while k <= steps {
            line.put(b"(field ");
            k += 1;
        }
        line.put(b"(deref ");
        line.put(object.get());
        line.put(b")");
        k = 0;
        while k < steps {
            let cl = self.cpp.class_at(path_cls[k]);
            line.put(b" ");
            super::support::put_base_field_name(&cl, 0, line);
            line.put(b")");
            k += 1;
        }
        line.put(b" __vptr)");
        if root != c {
            line.put(b")");
        }
    }
}

fn contains(hay: &[u8], b: u8) -> bool {
    let mut i = 0;
    while i < hay.len() {
        if hay[i] == b {
            return true;
        }
        i += 1;
    }
    false
}
