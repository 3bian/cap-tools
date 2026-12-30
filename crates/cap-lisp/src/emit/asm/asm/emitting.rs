// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::filter::Filter;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_common::window::output::Output;
use cap_common::window::store::Store;
use cap_common_riscv::encoding::registers::callee_saved_index;
use cap_common_riscv::encoding::registers::float_callee_saved_index;

use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::types::key::Key;

use super::CAP_REMAT_MAX;
use super::Emit;
use super::FAR_REACH;
use super::Linkage;
use super::NCR_NONE;
use super::NoCapRelocs;
use super::contains_bytes;
use super::stage_is;
use super::super::allocator::virtual_register;
use super::super::line::Line;
use super::super::line::RECORD;

pub struct Emitting {
    pub emit: Emit,
    pub(super) line: Line,
    pub(super) lines: Store,
    pub(super) ncr: NoCapRelocs,
}

impl Emitting {
    pub(super) fn end_function(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
    ) -> Result<(), Error> {
        let total = self.lines.length();
        let mut bound = 0u64;
        let mut record = 0;
        self.emit.has_cfi = false;
        while record < total {
            if self.line.load(system, &mut self.lines, &mut record)? {
                let head = self.line.head();
                let scan_regs = head != b"slot"
                    && head != b"param"
                    && head != b"label"
                    && head != b"loc"
                    && head != b"result";
                let max_callee = if self.emit.cheriot || self.emit.arguments == 6 {
                    1
                } else {
                    11
                };
                let mut registers = 0u64;
                let mut t = 0;
                let mut prev_slot = false;
                while t < self.line.tokens() {
                    if !self.line.is_list(t) && !self.line.is_end(t) && !self.line.is_text(t) {
                        let w = self.line.text(t);
                        if !w.is_empty() && w[0] == b'%' {
                            registers += 1;
                        }
                        if scan_regs && !prev_slot {
                            if let Some(k) = callee_saved_index(w) {
                                if k < max_callee {
                                    self.emit.frame.callee |= 1 << k;
                                }
                            } else if w == b"s0"
                                || w == b"x8"
                                || w == b"fp"
                                || w == b"cs0"
                                || w == b"c8"
                                || w == b"cfp"
                            {
                                self.emit.frame.callee |= 1 << 11;
                            }
                            if let Some(fk) = float_callee_saved_index(w) {
                                self.emit.frame.float_callee |= 1 << fk;
                            }
                        }
                        prev_slot = w == b"slot";
                    } else {
                        prev_slot = false;
                    }
                    t += 1;
                }
                if head.starts_with(b".cfi_") {
                    self.emit.has_cfi = true;
                }
                if head == b"addr" && self.line.children(0) >= 3 {
                    let src = self.line.child(0, 2);
                    if self.line.is_list(src) && self.line.text(self.line.child(src, 0)) == b"slot" {
                        self.emit.frame_addr_taken = true;
                    }
                }
                if self.line.children(0) >= 2
                    && self.line.text(self.line.child(0, 1)) == b"sp"
                    && (head == b"add"
                        || head == b"addi"
                        || head == b"sub"
                        || head == b"cincaddr"
                        || head == b"cincaddrimm"
                        || head == b"cmove"
                        || head == b"yadd"
                        || head == b"yaddi"
                        || head == b"ymv")
                {
                    self.emit.frame.dynamic_sp = true;
                }
                if head == b"call"
                    || head == b"jalr"
                    || head == b"cjalr"
                    || head == b"asm-text"
                    || head == b"asm-operands"
                    || head.starts_with(b"cmpxchg")
                {
                    self.emit.frame.has_call = true;
                }
                bound += match head {
                    b"label" | b"loc" | b"param" | b"slot" | b"result" | b"scope-push"
                    | b"scope-pop" => 0,
                    b"return" => 64 + 4 * registers,
                    b"call" => 32 + 8 * registers,
                    _ => 8 + 4 * registers,
                };
            }
        }
        self.emit.prepare_varargs();
        let est_saved = self.emit.saved();
        let est_layout = self.emit.frame.size(
            self.emit.xlen,
            self.emit.cap,
            est_saved,
            self.emit.flen,
            self.emit.entry,
        );
        if est_layout.size < 2048 {
            bound = 0;
            let mut rec2 = 0;
            while rec2 < total {
                if self.line.load(system, &mut self.lines, &mut rec2)? {
                    let mut regs = 0u64;
                    let mut t = 0;
                    while t < self.line.tokens() {
                        if !self.line.is_list(t) && !self.line.is_end(t) && !self.line.is_text(t) {
                            let w = self.line.text(t);
                            if !w.is_empty() && w[0] == b'%' {
                                regs += 1;
                            }
                        }
                        t += 1;
                    }
                    let head = self.line.head();
                    bound += match head {
                        b"label" | b"loc" | b"param" | b"slot" | b"result" | b"scope-push"
                        | b"scope-pop" => 0,
                        b"return" => 12 + 2 * regs,
                        b"call" => 10 + 2 * regs,
                        _ => 2 + regs,
                    };
                }
            }
        }
        self.emit.far = bound * 4 > FAR_REACH;
        self.emit.begin_body(system, out, report)?;
        let mut record = 0;
        let mut peek = Line::new();
        while record < total {
            if self.line.load(system, &mut self.lines, &mut record)? {
                let is_last = record >= total;
                self.emit.tail_call_next = false;
                let mut skip_after_tail = 0u64;
                if self.line.head() == b"call"
                    && !self.emit.frame_addr_taken
                    && self.emit.frame.outgoing == 0
                    && !self.emit.frame.dynamic_sp
                    && !self.emit.attrs.naked
                    && !self.emit.attrs.entry
                    && self.emit.attrs.interrupts == 0
                    && self.emit.layout.millicode_bytes == 0
                {
                    let res = self.line.child(0, 3);
                    let void_res =
                        self.line.is_list(res) && self.line.is_end(self.line.child(res, 0));
                    let single_scalar_res = self.line.is_list(res)
                        && self.line.children(res) == 2
                        && (self.line.text(self.line.child(res, 0)) == b"int"
                            || self.line.text(self.line.child(res, 0)) == b"cap");
                    let cname = self.line.text(self.line.child(0, 1));
                    let is_self_tail = cname == &self.emit.name[..self.emit.name_length];
                    let is_cheriot_comp_void = self.emit.cheriot
                        && self.emit.current_compartment().1 > 0
                        && self.emit.frame.named_max() == 0
                        && void_res;
                    if virtual_register(cname).is_none() && (is_self_tail || is_cheriot_comp_void) {
                        if void_res
                            && Emitting::followed_by_tail_return(
                                system,
                                &mut self.lines,
                                record,
                                total,
                                &mut peek,
                                None,
                                is_cheriot_comp_void,
                                &mut skip_after_tail,
                            )?
                        {
                            self.emit.tail_call_next = true;
                        } else if is_self_tail && single_scalar_res {
                            let mut rbuf = [0u8; NAME_BYTES];
                            let rtok = self.line.text(self.line.child(res, 1));
                            let rlen = rtok.len().min(NAME_BYTES);
                            rbuf[..rlen].copy_from_slice(&rtok[..rlen]);
                            if rlen > 0
                                && Emitting::followed_by_tail_return(
                                    system,
                                    &mut self.lines,
                                    record,
                                    total,
                                    &mut peek,
                                    Some(&rbuf[..rlen]),
                                    false,
                                    &mut skip_after_tail,
                                )?
                            {
                                self.emit.tail_call_next = true;
                            }
                        }
                    }
                }
                self.emit
                    .statement(system, out, report, &self.line, is_last)?;
                if self.emit.tail_call_next && skip_after_tail > record {
                    record = skip_after_tail;
                }
                self.emit.tail_call_next = false;
            } else {
                report.bare(system, b"F004", b"not emitted: a malformed lowered line");
            }
        }
        self.emit.end_body(system, out)?;
        let registers = self.emit.entry_registers;
        self.emit.export_entry(system, out, report, registers)
    }

    pub fn finish(&mut self, system: &mut System) {
        self.lines.finish(system);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn followed_by_tail_return(
        system: &mut System,
        lines: &mut Store,
        start: u64,
        total: u64,
        peek: &mut Line,
        expected_val: Option<&[u8]>,
        allow_scope_pop: bool,
        skip_to: &mut u64,
    ) -> Result<bool, Error> {
        let mut pos = start;
        let mut target_lbl = [0u8; NAME_BYTES];
        let mut target_len = 0usize;
        let mut cur_buf = [0u8; NAME_BYTES];
        let mut cur_len = 0usize;
        if let Some(tok) = expected_val {
            let take = tok.len().min(NAME_BYTES);
            cur_buf[..take].copy_from_slice(&tok[..take]);
            cur_len = take;
        }
        let mut saw_label_or_jump = false;
        let mut steps = 0usize;
        while pos < total && steps < 64 {
            steps += 1;
            if !peek.load(system, lines, &mut pos)? {
                return Ok(false);
            }
            let h = peek.head();
            if target_len > 0 {
                if h == b"label" && peek.text(peek.child(0, 1)) == &target_lbl[..target_len] {
                    target_len = 0;
                }
                continue;
            }
            if h == b"loc" || (allow_scope_pop && (h == b"scope-push" || h == b"scope-pop")) {
                continue;
            }
            if h == b"label" {
                saw_label_or_jump = true;
                continue;
            }
            // Follow pure register-to-register result copy `(addi dst cur 0)` / `(mv|ymv|cmove dst cur)`
            // produced by `if` / `match` join blocks before `(return dst)`.
            if cur_len > 0 {
                let is_copy = (h == b"addi"
                    && peek.children(0) == 4
                    && peek.text(peek.child(0, 2)) == &cur_buf[..cur_len]
                    && peek.text(peek.child(0, 3)) == b"0")
                    || ((h == b"mv" || h == b"ymv" || h == b"cmove")
                        && peek.children(0) == 3
                        && peek.text(peek.child(0, 2)) == &cur_buf[..cur_len]);
                if is_copy {
                    let dst = peek.text(peek.child(0, 1));
                    if !dst.is_empty() && dst.len() <= NAME_BYTES {
                        cur_buf[..dst.len()].copy_from_slice(dst);
                        cur_len = dst.len();
                        continue;
                    }
                }
            }
            if h == b"return" {
                let ok = if expected_val.is_none() {
                    peek.is_end(peek.child(0, 1))
                } else {
                    let a1 = peek.child(0, 1);
                    !peek.is_end(a1)
                        && peek.is_end(peek.child(0, 2))
                        && peek.text(a1) == &cur_buf[..cur_len]
                };
                if ok && !saw_label_or_jump {
                    *skip_to = pos;
                }
                return Ok(ok);
            }
            if (h == b"jal" || h == b"cjal") && peek.text(peek.child(0, 1)) == b"zero" {
                let lbl = peek.text(peek.child(0, 2));
                if !lbl.is_empty() && lbl.len() <= NAME_BYTES {
                    target_lbl[..lbl.len()].copy_from_slice(lbl);
                    target_len = lbl.len();
                    saw_label_or_jump = true;
                    continue;
                }
            }
            return Ok(false);
        }
        Ok(false)
    }

    pub fn form(
        &mut self,
        system: &mut System,
        filter: &mut Filter,
        report: &mut Report,
    ) -> Result<bool, Error> {
        let nodes = &mut filter.nodes;
        let out = &mut filter.output;
        let root = nodes.get(system, 0)?;
        let mut head = [0u8; NAME_BYTES];
        let mut hl = 0;
        if root.kind == Kind::List && root.first != NO_NODE {
            let h = nodes.get(system, root.first)?;
            if h.kind == Kind::Symbol {
                hl = nodes.text(system, &h, &mut head)?.min(NAME_BYTES);
            }
        }
        let h = &head[..hl];
        let e = &mut self.emit;
        if !e.module_seen {
            e.module_seen = true;
            if h != b"ns" || !stage_is(system, nodes, b":lowered")? {
                report.error(
                    system,
                    nodes,
                    b"E008",
                    0,
                    b"`cap-lisp emit` reads lowered LISP, the output of `cap-lisp lower`",
                );
                return Ok(false);
            }
            let ns_name = nodes.get(system, root.first)?.next;
            if ns_name != NO_NODE {
                let attrs = nodes.get(system, ns_name)?.next;
                let mut b = [0u8; NAME_BYTES];
                if attrs != NO_NODE
                    && let Some(n) = crate::shape::shape::attr_text(
                        system,
                        nodes,
                        attrs,
                        b":compartment",
                        &mut b,
                    )?
                {
                    e.set_unit_compartment(&b[..n]);
                }
            }
            if e.rvy {
                let mode: &[u8] = if e.purecap { b"cap" } else { b"int" };
                e.instruction(system, out, &[b".pointer-mode", mode])?;
            }
            return Ok(true);
        }
        if e.function {
            if h == b"end-function" {
                e.function = false;
                self.end_function(system, out, report)?;
                return Ok(true);
            }
            return self.keep(system, nodes, report);
        }
        match h {
            b"function" => {
                let name = nodes.get(system, root.first)?.next;
                let node = nodes.get(system, name)?;
                let n = nodes.text(system, &node, &mut e.name)?;
                if n > NAME_BYTES {
                    report.error(
                        system,
                        nodes,
                        b"F004",
                        name,
                        b"not emitted: a name longer than 260 bytes",
                    );
                    return Ok(false);
                }
                e.name_length = n;
                e.function = true;
                e.attrs = Linkage::read(system, nodes, node.next)?;
                if self.ncr.is_flagged(&e.name[..e.name_length]) {
                    e.attrs.no_cap_relocs = true;
                }
                if e.attrs.is_const {
                    e.attrs.weak = true;
                }
                let fname = &e.name[..e.name_length];
                if (fname.len() >= 16 && &fname[..16] == b"_ZN12_GLOBAL__N_")
                    || (fname.len() >= 17 && &fname[..17] == b"_ZNK12_GLOBAL__N_")
                    || contains_bytes(fname, b"__cap_lambda_")
                {
                    e.attrs.internal = true;
                } else if fname.ends_with(b"D0Ev")
                    || fname.ends_with(b"D1Ev")
                    || fname.ends_with(b"C1Ev")
                    || fname.starts_with(b"_ZSt")
                    || fname.starts_with(b"_ZNSt")
                    || fname.starts_with(b"_ZNKSt")
                    || (fname.starts_with(b"_Z") && contains_bytes(fname, b"I"))
                {
                    e.attrs.weak = true;
                }
                e.note_function_compartment();
                e.frame_addr_taken = false;
                e.frame.clear();
                e.cap_remat_state = [0; CAP_REMAT_MAX];
                e.cap_remat_slot = [u16::MAX; CAP_REMAT_MAX];
                e.cap_remat_off = [0; CAP_REMAT_MAX];
                e.cap_remat_bounds = [-1i32; CAP_REMAT_MAX];
                e.cap_compact_map = [0; CAP_REMAT_MAX];
                e.cap_write_count = [0; CAP_REMAT_MAX];
                e.cap_alias_src = [0; CAP_REMAT_MAX];
                e.cap_def_bb = [0; CAP_REMAT_MAX];
                e.cap_def_pos = [0; CAP_REMAT_MAX];
                e.cap_first_use = [u32::MAX; CAP_REMAT_MAX];
                e.cap_scan_pos = 0;
                e.cap_scan_bb = 0;
                e.last_slot_addr_len = 0;
                e.last_slot_addr_slot = u16::MAX;
                e.last_slot_addr_off = 0;
                e.note_line = 0;
                e.note_label_count = 0;
                e.note_loop_count = 0;
                e.param_count = 0;
                self.lines.truncate(0);
            }
            b"global" => e.global(system, nodes, out, report)?,
            b"bytes" | b"address" | b"capability" => e.data_bytes(system, nodes, out)?,
            b"part" => {
                let n_at = nodes.get(system, root.first)?.next;
                let nn = nodes.get(system, n_at)?;
                let an = nodes.get(system, nn.next)?;
                let on = nodes.get(system, an.next)?;
                let ln = nodes.get(system, on.next)?;
                let mut name = [0u8; NAME_BYTES];
                let nl = nodes.text(system, &nn, &mut name)?.min(NAME_BYTES);
                let mut array = [0u8; NAME_BYTES];
                let al = nodes.text(system, &an, &mut array)?.min(NAME_BYTES);
                let mut ok = Key::new();
                ok.number(on.value, false);
                let mut sum = [0u8; NAME_BYTES + 48];
                let pieces: [&[u8]; 5] = [b"(+ ", &array[..al], b" ", ok.get(), b")"];
                let mut sl = 0;
                let mut i = 0;
                while i < pieces.len() {
                    sum[sl..sl + pieces[i].len()].copy_from_slice(pieces[i]);
                    sl += pieces[i].len();
                    i += 1;
                }
                let mut lk = Key::new();
                lk.number(ln.value, false);
                e.instruction(system, out, &[b".set", &name[..nl], &sum[..sl]])?;
                e.instruction(system, out, &[b".size", &name[..nl], lk.get()])?;
            }
            b"loc" => {
                if self.line.encode(system, nodes, 0)? && self.line.ready() {
                    self.emit.loc_line(system, out, &self.line)?;
                }
            }
            b"declare" | b"extern" => {
                e.note_declaration(system, nodes, report)?;
                let name_at = nodes.get(system, root.first)?.next;
                if name_at != NO_NODE {
                    let nn = nodes.get(system, name_at)?;
                    let next_at = nn.next;
                    if next_at != NO_NODE
                        && crate::shape::shape::is_map(&nodes.get(system, next_at)?)
                    {
                        let linkage = Linkage::read(system, nodes, next_at)?;
                        if linkage.weak {
                            let mut a = [0u8; NAME_BYTES];
                            let al = nodes.text(system, &nn, &mut a)?.min(NAME_BYTES);
                            let sym = crate::emit::emit::linker(&a[..al]);
                            e.instruction(system, out, &[b".weak", sym])?;
                        }
                    }
                }
            }
            b"import" | b"mmio-import" | b"declare-record" => {}
            b"defalias" => {
                let h_at = nodes.get(system, root.first)?.next;
                let hn = nodes.get(system, h_at)?;
                let next_at = hn.next;
                let mut linkage = Linkage::new();
                let gn_at = if next_at != NO_NODE
                    && crate::shape::shape::is_map(&nodes.get(system, next_at)?)
                {
                    linkage = Linkage::read(system, nodes, next_at)?;
                    nodes.get(system, next_at)?.next
                } else {
                    next_at
                };
                let gn = nodes.get(system, gn_at)?;
                let mut a = [0u8; NAME_BYTES];
                let al = nodes.text(system, &hn, &mut a)?.min(NAME_BYTES);
                let mut g = [0u8; NAME_BYTES];
                let gl = nodes.text(system, &gn, &mut g)?.min(NAME_BYTES);
                linkage.linkage(e, system, out, &a[..al])?;
                e.instruction(system, out, &[b".type", &a[..al], b"function"])?;
                e.instruction(system, out, &[b".set", &a[..al], &g[..gl]])?;
                e.export_alias(system, out, &a[..al], &g[..gl])?;
            }
            b"asm-global" => {
                let mut at = nodes.get(system, root.first)?.next;
                if at != NO_NODE && crate::shape::shape::is_map(&nodes.get(system, at)?) {
                    at = nodes.get(system, at)?.next;
                }
                while at != NO_NODE {
                    let an = nodes.get(system, at)?;
                    let mut handled_set = false;
                    if an.kind == Kind::List && an.first != NO_NODE {
                        let fh = nodes.get(system, an.first)?;
                        if nodes.is(system, &fh, b".set")? && fh.next != NO_NODE {
                            let lhs = nodes.get(system, fh.next)?;
                            if lhs.next != NO_NODE {
                                let rhs = nodes.get(system, lhs.next)?;
                                let mut a = [0u8; NAME_BYTES];
                                let al = nodes.text(system, &lhs, &mut a)?.min(NAME_BYTES);
                                let mut b = [0u8; NAME_BYTES];
                                let bl = nodes.text(system, &rhs, &mut b)?.min(NAME_BYTES);
                                let bs = if bl > 4 && &b[..4] == b"cxx/" {
                                    &b[4..bl]
                                } else if bl > 2 && &b[..2] == b"c/" {
                                    &b[2..bl]
                                } else {
                                    &b[..bl]
                                };
                                e.instruction(system, out, &[b".set", &a[..al], bs])?;
                                handled_set = true;
                            }
                        }
                    }
                    if !handled_set {
                        filter.printer.datum(system, nodes, at, out)?;
                        out.write(system, b"\n").map_err(Error::Window)?;
                    }
                    at = nodes.get(system, at)?.next;
                }
            }
            b"asm-text" => {
                filter.printer.datum(system, nodes, 0, out)?;
                out.write(system, b"\n").map_err(Error::Window)?;
            }
            _ => {
                report.error(system, nodes, b"E008", 0, b"not a form of lowered LISP");
            }
        }
        Ok(true)
    }

    pub(super) fn keep(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
    ) -> Result<bool, Error> {
        self.emit.note(system, nodes, report)?;
        if !self.line.encode(system, nodes, 0)? {
            report.error(
                system,
                nodes,
                b"F004",
                0,
                b"not emitted: a lowered line longer than 16384 bytes",
            );
            return Ok(true);
        }
        self.line.save(system, &mut self.lines)?;
        Ok(true)
    }

    pub fn new(system: &mut System, directory: &[u8], target: &Target) -> Result<Emitting, Error> {
        Ok(Emitting {
            emit: Emit::new(target),
            line: Line::new(),
            lines: Store::new(system, directory, RECORD, 2).map_err(Error::Window)?,
            ncr: NoCapRelocs::new(),
        })
    }

    pub fn resolve_no_cap_relocs(&mut self) {
        self.ncr.resolve();
    }

    pub fn scan_no_cap_relocs(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<(), Error> {
        let root = nodes.get(system, 0)?;
        if root.kind != Kind::List || root.first == NO_NODE {
            return Ok(());
        }
        let h = nodes.get(system, root.first)?;
        if h.kind != Kind::Symbol {
            return Ok(());
        }
        let mut head = [0u8; NAME_BYTES];
        let hl = nodes.text(system, &h, &mut head)?.min(NAME_BYTES);
        match &head[..hl] {
            b"function" => {
                let name_idx = h.next;
                if name_idx != NO_NODE {
                    let nn = nodes.get(system, name_idx)?;
                    let mut name = [0u8; NAME_BYTES];
                    let nl = nodes.text(system, &nn, &mut name)?.min(NAME_BYTES);
                    let linkage = Linkage::read(system, nodes, nn.next)?;
                    self.ncr
                        .record_func(&name[..nl], linkage.internal, linkage.no_cap_relocs);
                }
            }
            b"end-function" => {
                self.ncr.current = NCR_NONE;
            }
            b"call" if self.ncr.current != NCR_NONE && h.next != NO_NODE => {
                let cn = nodes.get(system, h.next)?;
                if cn.kind == Kind::Symbol {
                    let mut callee = [0u8; NAME_BYTES];
                    let cl = nodes.text(system, &cn, &mut callee)?.min(NAME_BYTES);
                    self.ncr.record_edge(&callee[..cl]);
                }
            }
            b"address" if self.ncr.current != NCR_NONE && h.next != NO_NODE => {
                let dst = nodes.get(system, h.next)?;
                if dst.next != NO_NODE {
                    let place = nodes.get(system, dst.next)?;
                    if place.kind == Kind::List && place.first != NO_NODE {
                        let pk = nodes.get(system, place.first)?;
                        if nodes.is(system, &pk, b"global")? && pk.next != NO_NODE {
                            let sym = nodes.get(system, pk.next)?;
                            if sym.kind == Kind::Symbol {
                                let mut callee = [0u8; NAME_BYTES];
                                let cl = nodes.text(system, &sym, &mut callee)?.min(NAME_BYTES);
                                self.ncr.record_edge(&callee[..cl]);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}
