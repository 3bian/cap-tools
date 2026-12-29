// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::analyze::analyze::{Check, text};
use crate::analyze::declarations::{
    CONTRACT_CONFINED, CONTRACT_EXTERN, CONTRACT_HAS_FAILS, CONTRACT_HAS_NEEDS,
    CONTRACT_NEVER_PANICS, CONTRACT_THREAD_BOUNDARY, CONTRACT_UNCONFINED, Contract,
};
use crate::report::Report;
use crate::shape::shape;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{Field, Shape, Ty, UNKNOWN, WRITE};
use crate::types::types::{BOOL, NEVER, REGIONS, UNIT};

impl Check {
    pub(crate) fn check_any_active_region_escape(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        ty: Ty,
        context: &[u8],
        report: &mut Report,
    ) -> Result<(), Error> {
        let mut i = 0;
        while i < self.active_region_count {
            let rw = self.active_regions[i];
            self.check_region_escape(system, nodes, index, ty, rw, context, report)?;
            i += 1;
        }
        Ok(())
    }

    pub(crate) fn check_call_contracts(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head_index: u32,
        callee_name: &[u8],
        arg_first: u32,
        report: &mut Report,
    ) -> Result<(), Error> {
        if self.lowering || self.ghost_depth > 0 || self.in_contract {
            return Ok(());
        }
        let callee = self
            .declarations
            .contract(system, callee_name)
            .map_err(Error::Window)?;
        let caller = self.current_contract;

        if self.unsafe_depth == 0 {
            if caller.flags & CONTRACT_CONFINED != 0 {
                if callee.flags & CONTRACT_UNCONFINED != 0 {
                    self.type_error(
                        system,
                        nodes,
                        report,
                        b"E005",
                        head_index,
                        &[
                            b"confined function cannot call :unconfined function `",
                            callee_name,
                            b"`",
                        ],
                    )?;
                } else if callee.flags & CONTRACT_EXTERN != 0
                    && callee.flags & CONTRACT_CONFINED == 0
                {
                    self.type_error(
                        system,
                        nodes,
                        report,
                        b"E005",
                        head_index,
                        &[
                            b"confined function cannot call unannotated extern C function `",
                            callee_name,
                            b"` outside (unsafe {:safety \"...\"} ...)",
                        ],
                    )?;
                }
            }
            if caller.flags & CONTRACT_HAS_NEEDS != 0
                && callee.flags & CONTRACT_EXTERN != 0
                && callee.flags & CONTRACT_HAS_NEEDS == 0
                && callee.flags & CONTRACT_CONFINED == 0
            {
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    head_index,
                    &[
                        b"extern C function `",
                        callee_name,
                        b"` lacks :needs declaration and cannot cross a capability-checked boundary without (unsafe {:safety \"...\"} ...)",
                    ],
                )?;
            }
        }

        let mut i = 0usize;
        while i < callee.needs_count as usize {
            let need = callee.needs[i];
            if !caller.has_need(need) && !self.has_provider(need) {
                let mut sname = [0u8; NAME_BYTES];
                let f = Field::new(need, UNKNOWN);
                let sl = self.types.field_name(system, &f, &mut sname)?;
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    head_index,
                    &[
                        b"call to `",
                        callee_name,
                        b"` requires :needs service `",
                        &sname[..sl],
                        b"`, which is neither declared in caller :needs nor supplied by with-provider",
                    ],
                )?;
            }
            i += 1;
        }

        let mut j = 0usize;
        while j < callee.fails_count as usize {
            let err = callee.fails[j];
            if !caller.has_fail(err) && !self.is_handled_fail(err) {
                let mut ename = [0u8; NAME_BYTES];
                let f = Field::new(err, UNKNOWN);
                let el = self.types.field_name(system, &f, &mut ename)?;
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    head_index,
                    &[
                        b"call to `",
                        callee_name,
                        b"` may fail with `",
                        &ename[..el],
                        b"`, which is neither declared in caller :fails nor caught by handle",
                    ],
                )?;
            }
            j += 1;
        }

        if callee.flags & CONTRACT_EXTERN != 0 && self.unsafe_depth == 0 {
            let mut at = arg_first;
            while at != NO_NODE {
                let aty = self.leases.type_at(system, at)?;
                if aty != UNKNOWN {
                    self.check_any_active_region_escape(
                        system,
                        nodes,
                        at,
                        aty,
                        b"cross extern C FFI boundary without (unsafe {:safety \"...\"} ...)",
                        report,
                    )?;
                    if callee.flags & CONTRACT_THREAD_BOUNDARY != 0
                        && !self.types.is_send(system, aty)?
                    {
                        self.type_error(
                            system,
                            nodes,
                            report,
                            b"E005",
                            at,
                            &[
                                b"non-:send/:sync value cannot cross extern C thread-boundary `",
                                callee_name,
                                b"` without (unsafe {:safety \"...\"} ...)",
                            ],
                        )?;
                    }
                }
                at = nodes.get(system, at)?.next;
            }
        }

        Ok(())
    }

    pub(crate) fn check_defn_contracts(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        attrs: u32,
        report: &mut Report,
    ) -> Result<(), Error> {
        if attrs == NO_NODE || !shape::is_map(&nodes.get(system, attrs)?) {
            return Ok(());
        }
        let keys: [&[u8]; 4] = [b":pre", b":post", b":invariant", b":model"];
        let mark = self.typed.mark();
        if self.result != UNKNOWN {
            self.typed.bind_typed(b"result", self.result);
        }
        let prev = self.in_contract;
        self.in_contract = true;
        let mut ki = 0;
        while ki < keys.len() {
            if let Some(expr) = shape::get(system, nodes, attrs, keys[ki])? {
                let en = nodes.get(system, expr)?;
                if en.kind == Kind::List {
                    let t = self.type_of(system, nodes, expr, report)?;
                    if ki < 3 && t != UNKNOWN {
                        self.expect(system, nodes, expr, t, BOOL, report)?;
                    }
                }
            }
            ki += 1;
        }
        self.in_contract = prev;
        self.typed.leave(mark);
        Ok(())
    }

    pub(crate) fn check_fail(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head: &Node,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let tag_idx = head.next;
        if tag_idx == NO_NODE {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                head.parent,
                &[b"the form is (fail ErrorTag [payload])"],
            )?;
            return Ok(NEVER);
        }
        let tag_node = nodes.get(system, tag_idx)?;
        let mut eb = [0u8; NAME_BYTES];
        let el = text(system, nodes, &tag_node, &mut eb)?;
        let err_name = strip_colon(&eb[..el]);
        if !self.lowering && !err_name.is_empty() && self.ghost_depth == 0 {
            let eword = self.types.word(system, err_name)?;
            if !self.current_contract.has_fail(eword) && !self.is_handled_fail(eword) {
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    tag_idx,
                    &[
                        b"unhandled (fail ",
                        err_name,
                        b"): declare :fails [",
                        err_name,
                        b"] on the function or catch it with (handle ...)",
                    ],
                )?;
            }
        }
        if tag_node.next != NO_NODE {
            self.type_from(system, nodes, tag_node.next, report)?;
        }
        Ok(NEVER)
    }

    pub(crate) fn check_ghost(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head: &Node,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        self.ghost_depth += 1;
        let _ = self.type_from(system, nodes, head.next, report)?;
        self.ghost_depth -= 1;
        Ok(UNIT)
    }

    pub(crate) fn check_handle(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head: &Node,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let clauses_idx = head.next;
        if clauses_idx == NO_NODE {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                head.parent,
                &[b"the form is (handle [ErrorTag handler ...] body...)"],
            )?;
            return Ok(UNKNOWN);
        }
        let clauses = nodes.get(system, clauses_idx)?;
        let saved = self.handled_fails_count;
        if shape::is_vector(&clauses) || shape::is_map(&clauses) {
            let mut at = clauses.first;
            while at != NO_NODE {
                let tag_node = nodes.get(system, at)?;
                let mut eb = [0u8; NAME_BYTES];
                let el = text(system, nodes, &tag_node, &mut eb)?;
                let err_name = strip_colon(&eb[..el]);
                if !err_name.is_empty() && self.handled_fails_count < self.handled_fails.len() {
                    self.handled_fails[self.handled_fails_count] =
                        self.types.word(system, err_name)?;
                    self.handled_fails_count += 1;
                }
                at = shape::next_pair(system, nodes, at)?;
            }
        }
        let body_ty = self.type_from(system, nodes, clauses.next, report)?;
        self.handled_fails_count = saved;
        if shape::is_vector(&clauses) || shape::is_map(&clauses) {
            let mut at = clauses.first;
            while at != NO_NODE {
                let handler = nodes.get(system, at)?.next;
                if handler != NO_NODE {
                    let _ = self.type_of(system, nodes, handler, report)?;
                }
                at = shape::next_pair(system, nodes, at)?;
            }
        }
        Ok(body_ty)
    }

    pub(crate) fn check_old_new(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head: &Node,
        h: &[u8],
        report: &mut Report,
    ) -> Result<Ty, Error> {
        if !self.lowering && self.ghost_depth == 0 && !self.in_contract {
            self.type_error(
                system,
                nodes,
                report,
                b"E005",
                head.parent,
                &[
                    b"`",
                    h,
                    b"` may only appear in contracts (:pre, :post, :invariant, :model) or (ghost ...)",
                ],
            )?;
        }
        if head.next == NO_NODE {
            return Ok(UNKNOWN);
        }
        let t = self.type_of(system, nodes, head.next, report)?;
        if t == UNKNOWN || t == crate::types::info::INTEGER || t == crate::types::info::DECIMAL {
            return Ok(t);
        }
        let info = self.types.info(system, t)?;
        if info.shape == Shape::Lease {
            if info.mode != WRITE {
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"E005",
                    head.next,
                    &[b"`", h, b"` requires a mutable lease (lease write T)"],
                )?;
            }
            return Ok(info.element);
        }
        Ok(t)
    }

    pub(crate) fn check_record_contracts(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        ty: Ty,
        attrs: u32,
        report: &mut Report,
    ) -> Result<(), Error> {
        if attrs == NO_NODE || !shape::is_map(&nodes.get(system, attrs)?) {
            return Ok(());
        }
        let inv = shape::get(system, nodes, attrs, b":invariant")?;
        let model = shape::get(system, nodes, attrs, b":model")?;
        if inv.is_none() && model.is_none() {
            return Ok(());
        }
        let info = self.types.info(system, ty)?;
        let mark = self.typed.mark();
        self.typed.bind_typed(b"self", ty);
        let mut i = 0u64;
        while i < info.fields as u64 {
            let f = self.types.field(system, info.first + i)?;
            let mut fb = [0u8; NAME_BYTES];
            let fl = self.types.field_name(system, &f, &mut fb)?;
            if fl > 0 {
                if f.ghost {
                    self.typed.bind_ghost(&fb[..fl], f.ty, 0);
                } else {
                    self.typed.bind_typed(&fb[..fl], f.ty);
                }
            }
            i += 1;
        }
        let prev = self.in_contract;
        self.in_contract = true;
        if let Some(expr) = inv {
            let t = self.type_of(system, nodes, expr, report)?;
            if t != UNKNOWN {
                self.expect(system, nodes, expr, t, BOOL, report)?;
            }
        }
        if let Some(expr) = model {
            let _ = self.type_of(system, nodes, expr, report)?;
        }
        self.in_contract = prev;
        self.typed.leave(mark);
        Ok(())
    }

    pub(crate) fn check_region_alloc(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head: &Node,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let reg_idx = head.next;
        if reg_idx == NO_NODE {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                head.parent,
                &[b"the form is (region-alloc r0 TYPE [init])"],
            )?;
            return Ok(UNKNOWN);
        }
        let reg_node = nodes.get(system, reg_idx)?;
        let mut rb = [0u8; NAME_BYTES];
        let rl = text(system, nodes, &reg_node, &mut rb)?;
        let rword = self.types.word(system, &rb[..rl])?;
        let mut in_scope = false;
        let mut i = 0;
        while i < self.active_region_count {
            if self.active_regions[i] == rword {
                in_scope = true;
            }
            i += 1;
        }
        if !self.lowering && !in_scope {
            self.type_error(
                system,
                nodes,
                report,
                b"L006",
                reg_idx,
                &[
                    b"region `",
                    &rb[..rl],
                    b"` is not active; allocate inside (with-region ",
                    &rb[..rl],
                    b" ...)",
                ],
            )?;
        }
        let ty_idx = reg_node.next;
        if ty_idx == NO_NODE {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                head.parent,
                &[b"the form is (region-alloc r0 TYPE [init])"],
            )?;
            return Ok(UNKNOWN);
        }
        let ty = self.read_type(system, nodes, ty_idx, report)?;
        let init_idx = nodes.get(system, ty_idx)?.next;
        if init_idx != NO_NODE {
            let have = self.type_of(system, nodes, init_idx, report)?;
            self.expect(system, nodes, init_idx, have, ty, report)?;
        }
        if ty == UNKNOWN {
            return Ok(UNKNOWN);
        }
        self.types.lease_in_region(system, ty, true, &rb[..rl])
    }

    pub(crate) fn check_region_escape(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        ty: Ty,
        region_word: u32,
        context: &[u8],
        report: &mut Report,
    ) -> Result<(), Error> {
        if ty == UNKNOWN
            || ty == crate::types::info::INTEGER
            || ty == crate::types::info::DECIMAL
            || ty == NEVER
            || ty == UNIT
        {
            return Ok(());
        }
        let mut regs = [0u32; REGIONS];
        let (count, _) = self.types.lease_regions(system, ty, &mut regs)?;
        let mut i = 0;
        while i < count {
            if regs[i] == region_word {
                let mut rname = [0u8; NAME_BYTES];
                let f = Field::new(region_word, UNKNOWN);
                let rl = self.types.field_name(system, &f, &mut rname)?;
                self.type_error(
                    system,
                    nodes,
                    report,
                    b"L006",
                    index,
                    &[
                        b"pointer or lease bound to lexical region `",
                        &rname[..rl],
                        b"` cannot ",
                        context,
                    ],
                )?;
                return Ok(());
            }
            i += 1;
        }
        Ok(())
    }

    pub(crate) fn check_spawn(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head: &Node,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let fn_idx = head.next;
        if fn_idx == NO_NODE {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                head.parent,
                &[b"the form is (spawn fn-name args...)"],
            )?;
            return Ok(UNIT);
        }
        let fn_node = nodes.get(system, fn_idx)?;
        let mut fn_is_decl = false;
        if fn_node.kind == Kind::Symbol {
            let mut nb = [0u8; NAME_BYTES];
            let nl = text(system, nodes, &fn_node, &mut nb)?;
            if let Ok(Some(v)) = self.declarations.value(system, &nb[..nl])
                && v.function
            {
                fn_is_decl = true;
            }
        }
        if !fn_is_decl {
            let _ = self.type_of(system, nodes, fn_idx, report)?;
        }
        let mut at = fn_node.next;
        while at != NO_NODE {
            let have = self.type_of(system, nodes, at, report)?;
            if self.unsafe_depth == 0
                && have != UNKNOWN
                && have != crate::types::info::INTEGER
                && have != crate::types::info::DECIMAL
            {
                let info = self.types.info(system, have)?;
                if info.shape == Shape::Lease && info.mode == crate::types::info::READ {
                    if !self.types.is_sync(system, info.element)? {
                        let mut tt = [0u8; 512];
                        let tn = self.types.text(system, have, &mut tt)?;
                        self.type_error(
                            system,
                            nodes,
                            report,
                            b"E005",
                            at,
                            &[
                                b"cannot share non-:sync reference ",
                                &tt[..tn],
                                b" across spawn thread boundary",
                            ],
                        )?;
                    }
                } else if !self.types.is_send(system, have)? {
                    let mut tt = [0u8; 512];
                    let tn = self.types.text(system, have, &mut tt)?;
                    self.type_error(
                        system,
                        nodes,
                        report,
                        b"E005",
                        at,
                        &[
                            b"cannot transfer non-:send value ",
                            &tt[..tn],
                            b" across spawn thread boundary",
                        ],
                    )?;
                }
                self.check_any_active_region_escape(
                    system,
                    nodes,
                    at,
                    have,
                    b"cross spawn thread boundary",
                    report,
                )?;
            }
            at = nodes.get(system, at)?.next;
        }
        Ok(UNIT)
    }

    pub(crate) fn check_with_provider(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head: &Node,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let spec_idx = head.next;
        if spec_idx == NO_NODE {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                head.parent,
                &[b"the form is (with-provider [Service impl-fn ...] body...)"],
            )?;
            return Ok(UNKNOWN);
        }
        let saved = self.push_providers_node(system, nodes, spec_idx, Some(report))?;
        let body = nodes.get(system, spec_idx)?.next;
        let ty = self.type_from(system, nodes, body, report)?;
        self.provided_count = saved;
        Ok(ty)
    }

    pub(crate) fn check_with_region(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head: &Node,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let reg_idx = head.next;
        if reg_idx == NO_NODE {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                head.parent,
                &[b"the form is (with-region r0 body...)"],
            )?;
            return Ok(UNKNOWN);
        }
        let reg_node = nodes.get(system, reg_idx)?;
        if reg_node.kind != Kind::Symbol {
            self.type_error(
                system,
                nodes,
                report,
                b"E002",
                reg_idx,
                &[b"with-region expects a region symbol name"],
            )?;
            return Ok(UNKNOWN);
        }
        let mut rb = [0u8; NAME_BYTES];
        let rl = text(system, nodes, &reg_node, &mut rb)?;
        let rword = self.types.word(system, &rb[..rl])?;
        let pushed = if self.active_region_count < self.active_regions.len() {
            self.active_regions[self.active_region_count] = rword;
            self.active_region_count += 1;
            true
        } else {
            false
        };
        let res = self.type_from(system, nodes, reg_node.next, report)?;
        if pushed {
            self.active_region_count -= 1;
        }
        self.check_region_escape(
            system,
            nodes,
            head.parent,
            res,
            rword,
            b"escape (with-region ...)",
            report,
        )?;
        Ok(res)
    }

    pub(crate) fn has_provider(&self, word: u32) -> bool {
        let mut i = self.provided_count;
        while i > 0 {
            i -= 1;
            if self.provided[i].0 == word {
                return true;
            }
        }
        false
    }

    pub(crate) fn is_ghost_place(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        place: u32,
    ) -> Result<bool, Error> {
        let mut at = place;
        let mut depth = 0;
        while at != NO_NODE && depth < 16 {
            depth += 1;
            let n = nodes.get(system, at)?;
            if n.kind == Kind::Symbol {
                let mut t = [0u8; NAME_BYTES];
                let l = text(system, nodes, &n, &mut t)?;
                return Ok(self.typed.is_ghost(&t[..l]));
            }
            if n.kind != Kind::List || n.first == NO_NODE {
                return Ok(false);
            }
            let h = nodes.get(system, n.first)?;
            if nodes.is(system, &h, b"field")? && h.next != NO_NODE {
                let base_ty = self.leases.type_at(system, h.next)?;
                let rec = self.pointee(system, base_ty)?;
                let fname_idx = nodes.get(system, h.next)?.next;
                if rec != UNKNOWN && fname_idx != NO_NODE {
                    let fn_node = nodes.get(system, fname_idx)?;
                    let mut fb = [0u8; NAME_BYTES];
                    let fl = text(system, nodes, &fn_node, &mut fb)?;
                    if let Some((_, f)) = self.types.select(system, rec, &fb[..fl])?
                        && f.ghost
                    {
                        return Ok(true);
                    }
                }
                at = h.next;
                continue;
            }
            return Ok(false);
        }
        Ok(false)
    }

    pub(crate) fn is_handled_fail(&self, word: u32) -> bool {
        let mut i = self.handled_fails_count;
        while i > 0 {
            i -= 1;
            if self.handled_fails[i] == word {
                return true;
            }
        }
        false
    }

    pub(crate) fn note_contract(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: u32,
        is_extern: bool,
    ) -> Result<Contract, Error> {
        let attrs = nodes.get(system, name)?.next;
        let c = self.parse_contract(system, nodes, attrs, is_extern)?;
        let n = nodes.get(system, name)?;
        let mut t = [0u8; NAME_BYTES];
        let l = text(system, nodes, &n, &mut t)?;
        let directory = self.directory;
        self.declarations
            .set_contract(system, &directory[..self.directory_length], &t[..l], &c)
            .map_err(Error::Window)?;
        Ok(c)
    }

    pub(crate) fn parse_contract(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        attrs: u32,
        is_extern: bool,
    ) -> Result<Contract, Error> {
        let mut c = Contract::empty();
        if is_extern {
            c.flags |= CONTRACT_EXTERN;
        }
        if attrs == NO_NODE || !shape::is_map(&nodes.get(system, attrs)?) {
            return Ok(c);
        }
        let mut at = nodes.get(system, attrs)?.first;
        while at != NO_NODE {
            let k = nodes.get(system, at)?;
            if k.next == NO_NODE {
                break;
            }
            let v_idx = k.next;
            let v = nodes.get(system, v_idx)?;
            if nodes.is(system, &k, b":confined")? && nodes.is(system, &v, b"true")? {
                c.flags |= CONTRACT_CONFINED;
            } else if nodes.is(system, &k, b":unconfined")? && nodes.is(system, &v, b"true")? {
                c.flags |= CONTRACT_UNCONFINED;
            } else if nodes.is(system, &k, b":never-panics")? && nodes.is(system, &v, b"true")? {
                c.flags |= CONTRACT_NEVER_PANICS;
            } else if nodes.is(system, &k, b":thread-boundary")? && nodes.is(system, &v, b"true")? {
                c.flags |= CONTRACT_THREAD_BOUNDARY;
            } else if nodes.is(system, &k, b":extern")? && nodes.is(system, &v, b"true")? {
                c.flags |= CONTRACT_EXTERN;
            } else if nodes.is(system, &k, b":abi")? {
                let mut ab = [0u8; NAME_BYTES];
                let al = text(system, nodes, &v, &mut ab)?;
                let a = strip_colon(&ab[..al]);
                if a == b"c" || a == b"C" {
                    c.flags |= CONTRACT_EXTERN;
                }
            } else if nodes.is(system, &k, b":needs")? {
                c.flags |= CONTRACT_HAS_NEEDS;
                if shape::is_vector(&v) {
                    let mut item = v.first;
                    while item != NO_NODE {
                        let ino = nodes.get(system, item)?;
                        let mut nb = [0u8; NAME_BYTES];
                        let nl = text(system, nodes, &ino, &mut nb)?;
                        let s = strip_colon(&nb[..nl]);
                        if !s.is_empty() {
                            let w = self.types.word(system, s)?;
                            c.add_need(w);
                        }
                        item = ino.next;
                    }
                } else if shape::is_map(&v) {
                    let mut item = v.first;
                    while item != NO_NODE {
                        let ino = nodes.get(system, item)?;
                        let mut nb = [0u8; NAME_BYTES];
                        let nl = text(system, nodes, &ino, &mut nb)?;
                        let s = strip_colon(&nb[..nl]);
                        if !s.is_empty() {
                            let w = self.types.word(system, s)?;
                            c.add_need(w);
                        }
                        item = shape::next_pair(system, nodes, item)?;
                    }
                }
            } else if nodes.is(system, &k, b":fails")? {
                c.flags |= CONTRACT_HAS_FAILS;
                if shape::is_vector(&v) {
                    let mut item = v.first;
                    while item != NO_NODE {
                        let ino = nodes.get(system, item)?;
                        let mut nb = [0u8; NAME_BYTES];
                        let nl = text(system, nodes, &ino, &mut nb)?;
                        let s = strip_colon(&nb[..nl]);
                        if !s.is_empty() {
                            let w = self.types.word(system, s)?;
                            c.add_fail(w);
                        }
                        item = ino.next;
                    }
                } else if shape::is_map(&v) {
                    let mut item = v.first;
                    while item != NO_NODE {
                        let ino = nodes.get(system, item)?;
                        let mut nb = [0u8; NAME_BYTES];
                        let nl = text(system, nodes, &ino, &mut nb)?;
                        let s = strip_colon(&nb[..nl]);
                        if !s.is_empty() {
                            let w = self.types.word(system, s)?;
                            c.add_fail(w);
                        }
                        item = shape::next_pair(system, nodes, item)?;
                    }
                }
            }
            at = shape::next_pair(system, nodes, at)?;
        }
        Ok(c)
    }

    pub(crate) fn provider_for_name(
        &mut self,
        system: &mut System,
        name: &[u8],
    ) -> Result<Option<([u8; NAME_BYTES], usize)>, Error> {
        if self.provided_count == 0 {
            return Ok(None);
        }
        let w = self.types.find_word(system, name)?;
        let mut i = self.provided_count;
        while i > 0 {
            i -= 1;
            if self.provided[i].0 == w {
                return Ok(Some((self.provided[i].1, self.provided[i].2)));
            }
        }
        Ok(None)
    }

    pub(crate) fn push_providers_from_attrs(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        attrs: u32,
        report: Option<&mut Report>,
    ) -> Result<usize, Error> {
        if attrs == NO_NODE || !shape::is_map(&nodes.get(system, attrs)?) {
            return Ok(self.provided_count);
        }
        match shape::get(system, nodes, attrs, b":provide")? {
            Some(v) => self.push_providers_node(system, nodes, v, report),
            None => Ok(self.provided_count),
        }
    }

    pub(crate) fn push_providers_node(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        spec_idx: u32,
        mut report: Option<&mut Report>,
    ) -> Result<usize, Error> {
        let saved = self.provided_count;
        if spec_idx == NO_NODE {
            return Ok(saved);
        }
        let spec = nodes.get(system, spec_idx)?;
        if !shape::is_vector(&spec) && !shape::is_map(&spec) {
            return Ok(saved);
        }
        let mut at = spec.first;
        while at != NO_NODE {
            let svc_node = nodes.get(system, at)?;
            let impl_idx = svc_node.next;
            if impl_idx == NO_NODE {
                break;
            }
            let impl_node = nodes.get(system, impl_idx)?;
            let mut sb = [0u8; NAME_BYTES];
            let sl = text(system, nodes, &svc_node, &mut sb)?;
            let svc = strip_colon(&sb[..sl]);
            let mut ib = [0u8; NAME_BYTES];
            let il = text(system, nodes, &impl_node, &mut ib)?;
            if !svc.is_empty() && il > 0 && self.provided_count < self.provided.len() {
                if let Some(rep) = &mut report
                    && self
                        .declarations
                        .find(system, &ib[..il])
                        .map_err(Error::Window)?
                        .is_none()
                    && !self.locals.has(&ib[..il])
                {
                    self.type_error(
                        system,
                        nodes,
                        rep,
                        b"E003",
                        impl_idx,
                        &[
                            b"provider `",
                            &ib[..il],
                            b"` is not declared before this with-provider",
                        ],
                    )?;
                }
                let word = self.types.word(system, svc)?;
                let idx = self.provided_count;
                self.provided[idx].0 = word;
                self.provided[idx].1[..il].copy_from_slice(&ib[..il]);
                self.provided[idx].2 = il;
                self.provided_count += 1;
            }
            at = shape::next_pair(system, nodes, at)?;
        }
        Ok(saved)
    }
}

fn strip_colon(word: &[u8]) -> &[u8] {
    if word.len() > 1 && word[0] == b':' {
        &word[1..]
    } else {
        word
    }
}
