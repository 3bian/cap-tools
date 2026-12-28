// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::emitter::Emitter;
use cap_common::lisp::error::Error;
use cap_common::lisp::filter::Filter;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::shape;
use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_common::window::output::Output;
use cap_common::window::store::Store;

use super::allocator::{Virtual, virtual_register};
use super::assembly::{BSS, DATA, NO_SECTION, RODATA, TEXT};
use super::class::Class;
use super::convention::{Convention, Place};
use super::float::{Fields, float_register};
use super::frame::{Frame, Layout, SLOT_NAME};
use super::line::{Line, RECORD, integer};
use super::pseudo::fits12;
use super::register::Register;
use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::types::key::Key;
use cap_common_riscv::encoding::registers::{
    CALLEE_SAVED, FLOAT_CALLEE_SAVED, callee_saved_index, float_callee_saved_index, float_name,
    integer_name,
};
use cap_common_riscv::mnemonic::{inverse_branch, is_branch, is_store};

#[path = "atomic.rs"]
pub(crate) mod atomic;

const PARAMS: usize = 256;

const FAR_REACH: u64 = 4000;

#[derive(Clone, Copy)]
struct Param {
    at: u64,
    size: u64,
    align: u64,
    class: Class,
    fields: Fields,
}

const NCR_FUNCS: usize = 512;
const NCR_EDGES: usize = 2048;
const NCR_NONE: usize = usize::MAX;

fn fnv1a_name(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(0x100000001b3);
        i += 1;
    }
    h
}

struct NoCapRelocs {
    hashes: [u64; NCR_FUNCS],
    private: [bool; NCR_FUNCS],
    flagged: [bool; NCR_FUNCS],
    func_count: usize,
    edge_caller: [u16; NCR_EDGES],
    edge_callee: [u64; NCR_EDGES],
    edge_count: usize,
    current: usize,
    active: bool,
}

impl NoCapRelocs {
    fn new() -> NoCapRelocs {
        NoCapRelocs {
            hashes: [0; NCR_FUNCS],
            private: [false; NCR_FUNCS],
            flagged: [false; NCR_FUNCS],
            func_count: 0,
            edge_caller: [0; NCR_EDGES],
            edge_callee: [0; NCR_EDGES],
            edge_count: 0,
            current: NCR_NONE,
            active: false,
        }
    }

    fn record_func(&mut self, name: &[u8], private: bool, no_cap_relocs: bool) {
        if self.func_count >= NCR_FUNCS {
            self.current = NCR_NONE;
            return;
        }
        let idx = self.func_count;
        self.hashes[idx] = fnv1a_name(name);
        self.private[idx] = private;
        self.flagged[idx] = no_cap_relocs;
        if no_cap_relocs {
            self.active = true;
        }
        self.func_count += 1;
        self.current = idx;
    }

    fn record_edge(&mut self, callee: &[u8]) {
        if self.current != NCR_NONE && self.edge_count < NCR_EDGES {
            self.edge_caller[self.edge_count] = self.current as u16;
            self.edge_callee[self.edge_count] = fnv1a_name(callee);
            self.edge_count += 1;
        }
    }

    fn resolve(&mut self) {
        if !self.active {
            return;
        }
        let mut changed = true;
        while changed {
            changed = false;
            let mut e = 0;
            while e < self.edge_count {
                let caller = self.edge_caller[e] as usize;
                if caller < self.func_count && self.flagged[caller] {
                    let target = self.edge_callee[e];
                    let mut f = 0;
                    while f < self.func_count {
                        if self.hashes[f] == target && self.private[f] && !self.flagged[f] {
                            self.flagged[f] = true;
                            changed = true;
                        }
                        f += 1;
                    }
                }
                e += 1;
            }
        }
    }

    fn is_flagged(&self, name: &[u8]) -> bool {
        if !self.active {
            return false;
        }
        let h = fnv1a_name(name);
        let mut f = 0;
        while f < self.func_count {
            if self.hashes[f] == h && self.flagged[f] {
                return true;
            }
            f += 1;
        }
        false
    }
}

pub struct Emitting {
    pub emit: Emit,
    line: Line,
    lines: Store,
    ncr: NoCapRelocs,
}

pub(crate) const CAP_REMAT_MAX: usize = 256;

pub struct Emit {
    pub emitter: Emitter,
    pub(crate) xlen: u64,
    arguments: usize,
    entry: u64,
    pub(crate) cap: u64,
    pub(crate) flen: u64,
    pub(crate) purecap: bool,
    pub(crate) cheriot: bool,
    rvy: bool,
    rvc: bool,
    has_cfi: bool,
    frame: Frame,
    pub(crate) layout: Layout,
    params: [Param; PARAMS],
    param_count: usize,
    function: bool,
    pub(crate) name: [u8; NAME_BYTES],
    pub(crate) name_length: usize,
    pub(crate) attrs: Linkage,
    pub(crate) compartments: super::compartment::Compartments,
    pub(crate) entry_registers: u64,
    pub(crate) labels: u32,
    far: bool,
    pub(crate) section: u8,
    pub function_sections: bool,
    pub data_sections: bool,
    pub min_function_alignment: u64,
    pub patchable_total: u32,
    pub patchable_before: u32,
    pub shadow_call_stack: bool,
    pub sanitize_kcfi: bool,
    pub sanitize_cov_trace_pc: bool,
    pub no_cap_table_relocs: bool,
    pub save_restore: bool,
    module_seen: bool,
    tail_call_next: bool,
    sources: usize,
    result_class: Class,
    result_size: u64,
    result_fields: Fields,
    pub(crate) sp_cache: [(i128, u8, [u8; 8], u8); 4],
    pub(crate) cap_remat_state: [u8; CAP_REMAT_MAX],
    pub(crate) cap_remat_slot: [u16; CAP_REMAT_MAX],
    pub(crate) cap_remat_off: [i64; CAP_REMAT_MAX],
    pub(crate) cap_remat_bounds: [i32; CAP_REMAT_MAX],
    pub(crate) cap_compact_map: [u32; CAP_REMAT_MAX],
    cap_write_count: [u16; CAP_REMAT_MAX],
    cap_alias_src: [u8; CAP_REMAT_MAX],
    cap_def_bb: [u32; CAP_REMAT_MAX],
    cap_def_pos: [u32; CAP_REMAT_MAX],
    cap_first_use: [u32; CAP_REMAT_MAX],
    cap_scan_pos: u32,
    cap_scan_bb: u32,
    last_slot_addr_reg: [u8; 12],
    last_slot_addr_len: usize,
    last_slot_addr_slot: u16,
    last_slot_addr_off: i64,
    note_line: u32,
    note_labels: [(u64, u32); 512],
    note_label_count: usize,
    note_loops: [(u32, u32); 256],
    note_loop_count: usize,
    vararg_first_reg: usize,
    vararg_fixed_stack: u64,
}

impl Emitting {
    pub fn new(system: &mut System, directory: &[u8], target: &Target) -> Result<Emitting, Error> {
        Ok(Emitting {
            emit: Emit::new(target),
            line: Line::new(),
            lines: Store::new(system, directory, RECORD, 2).map_err(Error::Window)?,
            ncr: NoCapRelocs::new(),
        })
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

    pub fn resolve_no_cap_relocs(&mut self) {
        self.ncr.resolve();
    }

    pub fn finish(&mut self, system: &mut System) {
        self.lines.finish(system);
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
                e.frame.clear();
                e.cap_remat_state = [0; CAP_REMAT_MAX];
                e.cap_remat_slot = [u16::MAX; CAP_REMAT_MAX];
                e.cap_remat_off = [0; CAP_REMAT_MAX];
                e.cap_remat_bounds = [-1; CAP_REMAT_MAX];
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

    fn keep(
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

    fn end_function(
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
                if self.line.head() == b"call"
                    && self.emit.cheriot
                    && self.emit.current_compartment().1 > 0
                    && self.emit.frame.named_max() == 0
                    && self.emit.frame.outgoing == 0
                    && !self.emit.attrs.naked
                    && !self.emit.attrs.entry
                    && self.emit.attrs.interrupts == 0
                    && self.emit.layout.millicode_bytes == 0
                {
                    let res = self.line.child(0, 3);
                    let void_res =
                        self.line.is_list(res) && self.line.is_end(self.line.child(res, 0));
                    let cname = self.line.text(self.line.child(0, 1));
                    if void_res
                        && virtual_register(cname).is_none()
                        && Emitting::followed_by_void_return(
                            system,
                            &mut self.lines,
                            record,
                            total,
                            &mut peek,
                        )?
                    {
                        self.emit.tail_call_next = true;
                    }
                }
                self.emit
                    .statement(system, out, report, &self.line, is_last)?;
                self.emit.tail_call_next = false;
            } else {
                report.bare(system, b"F004", b"not emitted: a malformed lowered line");
            }
        }
        self.emit.end_body(system, out)?;
        let registers = self.emit.entry_registers;
        self.emit.export_entry(system, out, report, registers)
    }

    fn followed_by_void_return(
        system: &mut System,
        lines: &mut Store,
        start: u64,
        total: u64,
        peek: &mut Line,
    ) -> Result<bool, Error> {
        let mut pos = start;
        let mut target_lbl = [0u8; NAME_BYTES];
        let mut target_len = 0usize;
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
            if h == b"loc" || h == b"label" || h == b"scope-push" || h == b"scope-pop" {
                continue;
            }
            if h == b"return" {
                return Ok(peek.is_end(peek.child(0, 1)));
            }
            if (h == b"jal" || h == b"cjal") && peek.text(peek.child(0, 1)) == b"zero" {
                let lbl = peek.text(peek.child(0, 2));
                if !lbl.is_empty() && lbl.len() <= NAME_BYTES {
                    target_lbl[..lbl.len()].copy_from_slice(lbl);
                    target_len = lbl.len();
                    continue;
                }
            }
            return Ok(false);
        }
        Ok(false)
    }
}

impl Emit {
    pub fn new(target: &Target) -> Emit {
        let xlen = if target.isa.bits == 32 { 4 } else { 8 };
        let cheriot = target.capabilities.cheriot_hardware();
        let arguments = if target.has(b"ilp32e") || target.has(b"lp64e") || cheriot {
            6
        } else {
            8
        };
        let cap = if target.capabilities.hardware() {
            2 * xlen
        } else {
            0
        };
        let flen = if target.has(b"d") {
            8
        } else if target.has(b"f") {
            4
        } else {
            0
        };
        let purecap = target.capabilities.hardware() && target.capabilities.purecap();
        let frame = Frame::new();
        Emit {
            emitter: Emitter::new(),
            xlen,
            arguments,
            entry: if cheriot {
                16
            } else if arguments == 6 {
                xlen
            } else {
                16
            },
            cap,
            flen,
            purecap,
            cheriot,
            rvy: target.capabilities.y_hardware(),
            rvc: target.isa.extensions.has(b"c") || target.isa.extensions.has(b"zca"),
            has_cfi: false,
            layout: frame.size(xlen, 0, xlen, flen, 16),
            frame,
            params: [Param {
                at: 0,
                size: 0,
                align: 0,
                class: Class::Nothing,
                fields: Fields::new(),
            }; PARAMS],
            result_class: Class::Nothing,
            result_size: 0,
            result_fields: Fields::new(),
            sp_cache: [(0, 0, [0; 8], 0); 4],
            cap_remat_state: [0; CAP_REMAT_MAX],
            cap_remat_slot: [u16::MAX; CAP_REMAT_MAX],
            cap_remat_off: [0; CAP_REMAT_MAX],
            cap_remat_bounds: [-1; CAP_REMAT_MAX],
            cap_compact_map: [0; CAP_REMAT_MAX],
            cap_write_count: [0; CAP_REMAT_MAX],
            cap_alias_src: [0; CAP_REMAT_MAX],
            cap_def_bb: [0; CAP_REMAT_MAX],
            cap_def_pos: [0; CAP_REMAT_MAX],
            cap_first_use: [u32::MAX; CAP_REMAT_MAX],
            cap_scan_pos: 0,
            cap_scan_bb: 0,
            last_slot_addr_reg: [0; 12],
            last_slot_addr_len: 0,
            last_slot_addr_slot: u16::MAX,
            last_slot_addr_off: 0,
            note_line: 0,
            note_labels: [(0, 0); 512],
            note_label_count: 0,
            note_loops: [(0, 0); 256],
            note_loop_count: 0,
            vararg_first_reg: arguments,
            vararg_fixed_stack: 0,
            param_count: 0,
            function: false,
            attrs: Linkage::new(),
            name: [0u8; NAME_BYTES],
            name_length: 0,
            labels: 0,
            far: false,
            section: NO_SECTION,
            function_sections: false,
            data_sections: false,
            min_function_alignment: 0,
            patchable_total: 0,
            patchable_before: 0,
            shadow_call_stack: false,
            sanitize_kcfi: false,
            sanitize_cov_trace_pc: false,
            no_cap_table_relocs: false,
            save_restore: false,
            module_seen: false,
            compartments: super::compartment::Compartments::new(),
            entry_registers: 0,
            tail_call_next: false,
            sources: 0,
        }
    }

    fn note(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
    ) -> Result<(), Error> {
        self.note_line = self.note_line.saturating_add(1);
        let root = nodes.get(system, 0)?;
        let h = nodes.get(system, root.first)?;
        let line_is_addr = nodes.is(system, &h, b"addr")?;
        self.scan(system, nodes, 0, line_is_addr)?;
        if nodes.is(system, &h, b"scope-push")? {
            self.frame.push_scope();
            return Ok(());
        }
        if nodes.is(system, &h, b"scope-pop")? {
            self.frame.pop_scope(self.note_line);
            return Ok(());
        }
        if nodes.is(system, &h, b"label")? && h.next != NO_NODE {
            let ln = nodes.get(system, h.next)?;
            if ln.text_length <= NAME_BYTES as u64 {
                let mut lb = [0u8; NAME_BYTES];
                let ll = nodes.text(system, &ln, &mut lb)?;
                if self.note_label_count < self.note_labels.len() {
                    self.note_labels[self.note_label_count] =
                        (fnv1a_name(&lb[..ll]), self.note_line);
                    self.note_label_count += 1;
                } else {
                    self.frame.disable_scopes();
                }
            }
        } else if h.text_length <= 24 {
            let mut ht = [0u8; 24];
            let hl = nodes.text(system, &h, &mut ht)?;
            let hw = &ht[..hl];
            if (is_branch(hw) || hw == b"jal" || hw == b"j" || hw == b"cjal")
                && root.last != NO_NODE
            {
                let ln = nodes.get(system, root.last)?;
                if ln.kind == Kind::Symbol && ln.text_length <= NAME_BYTES as u64 {
                    let mut lb = [0u8; NAME_BYTES];
                    let ll = nodes.text(system, &ln, &mut lb)?;
                    let lh = fnv1a_name(&lb[..ll]);
                    let mut li = 0usize;
                    while li < self.note_label_count {
                        if self.note_labels[li].0 == lh && self.note_labels[li].1 <= self.note_line {
                            if self.note_loop_count < self.note_loops.len() {
                                self.note_loops[self.note_loop_count] =
                                    (self.note_labels[li].1, self.note_line);
                                self.note_loop_count += 1;
                            } else {
                                self.frame.disable_scopes();
                            }
                            break;
                        }
                        li += 1;
                    }
                }
            }
        }
        if nodes.is(system, &h, b"tagbody")? || nodes.is(system, &h, b"label-address")? {
            self.frame.disable_scopes();
        }
        if nodes.is(system, &h, b"param")? || nodes.is(system, &h, b"slot")? {
            let mut words = [0u64; 3];
            let mut name = [0u8; SLOT_NAME];
            let name_index = h.next;
            let nn = nodes.get(system, name_index)?;
            let n = nodes.text(system, &nn, &mut name)?;
            let mut at = nn.next;
            let mut k = 0;
            while at != NO_NODE && k < 2 {
                let v = nodes.get(system, at)?;
                words[k] = v.value as u64;
                k += 1;
                at = v.next;
            }
            let is_param = nodes.is(system, &h, b"param")?;
            let mut slot_align = words[1];
            if self.purecap && self.cap > 0 && words[0] >= self.cap && slot_align < self.cap {
                slot_align = self.cap;
            }
            if !(is_param && words[0] == 0 && words[1] == 0)
                && (n > SLOT_NAME || !self.frame.add(&name[..n], words[0], slot_align, is_param))
            {
                report.error(
                    system,
                    nodes,
                    b"F004",
                    0,
                    b"not emitted: more than 2048 slots, or a slot name longer than 80 bytes",
                );
                return Ok(());
            }
            if nodes.is(system, &h, b"param")? {
                let mut c = [0u8; 16];
                let mut fields = Fields::new();
                let cn = if at != NO_NODE {
                    let cv = nodes.get(system, at)?;
                    if cv.kind == Kind::List {
                        self.flat_fields(system, nodes, at, true, &mut fields)?;
                        c[..4].copy_from_slice(b"flat");
                        4
                    } else {
                        nodes.text(system, &cv, &mut c)?.min(16)
                    }
                } else {
                    0
                };
                let class = match Class::parse(&c[..cn]) {
                    Some(class) => class,
                    None => {
                        report.error(
                            system,
                            nodes,
                            b"F004",
                            0,
                            b"not emitted: a parameter of this class",
                        );
                        return Ok(());
                    }
                };
                if self.param_count == PARAMS {
                    report.error(
                        system,
                        nodes,
                        b"F004",
                        0,
                        b"not emitted: more than 256 parameters",
                    );
                    return Ok(());
                }
                let at = match self.frame.find(&name[..n]) {
                    Some(o) => o,
                    None => 0,
                };
                self.params[self.param_count] = Param {
                    at,
                    size: words[0],
                    align: words[1],
                    class,
                    fields,
                };
                self.param_count += 1;
            }
        }
        if nodes.is(system, &h, b"result")? && h.next != NO_NODE {
            let cv = nodes.get(system, h.next)?;
            self.result_fields = Fields::new();
            self.result_class = if cv.kind == Kind::List {
                let mut fields = Fields::new();
                self.flat_fields(system, nodes, h.next, false, &mut fields)?;
                self.result_fields = fields;
                Class::Flat
            } else {
                let mut c = [0u8; 16];
                let cn = nodes.text(system, &cv, &mut c)?.min(16);
                match Class::parse(&c[..cn]) {
                    Some(class) => class,
                    None => Class::Nothing,
                }
            };
            self.result_size = if cv.next != NO_NODE {
                nodes.get(system, cv.next)?.value as u64
            } else {
                0
            };
        }
        if nodes.is(system, &h, b"call")? {
            let stack = self.call_stack(system, nodes, h.next)?;
            if stack > self.frame.outgoing {
                self.frame.outgoing = stack;
            }
        }
        if self.cheriot {
            self.note_cap_remat(system, nodes, &h)?;
        }
        Ok(())
    }

    fn mark_cap_written_in(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Error> {
        if index == NO_NODE {
            return Ok(());
        }
        let node = nodes.get(system, index)?;
        if node.kind == Kind::List {
            let mut at = node.first;
            while at != NO_NODE {
                self.mark_cap_written_in(system, nodes, at)?;
                at = nodes.get(system, at)?.next;
            }
            return Ok(());
        }
        if node.kind != Kind::Symbol || node.text_length > 12 {
            return Ok(());
        }
        let mut t = [0u8; 12];
        let n = nodes.text(system, &node, &mut t)?;
        if let Some(Virtual::Capability(r)) = virtual_register(&t[..n])
            && r > 0
            && (r as usize) < CAP_REMAT_MAX
        {
            let ri = r as usize;
            self.cap_remat_state[ri] = 2;
            self.cap_write_count[ri] = self.cap_write_count[ri].saturating_add(1);
            self.cap_def_pos[ri] = self.cap_scan_pos;
            self.cap_def_bb[ri] = self.cap_scan_bb;
        }
        Ok(())
    }

    fn mark_cap_read_in(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Error> {
        if index == NO_NODE {
            return Ok(());
        }
        let node = nodes.get(system, index)?;
        if node.kind == Kind::List {
            let mut at = node.first;
            while at != NO_NODE {
                self.mark_cap_read_in(system, nodes, at)?;
                at = nodes.get(system, at)?.next;
            }
            return Ok(());
        }
        if node.kind != Kind::Symbol || node.text_length > 12 {
            return Ok(());
        }
        let mut t = [0u8; 12];
        let n = nodes.text(system, &node, &mut t)?;
        if let Some(Virtual::Capability(r)) = virtual_register(&t[..n])
            && r > 0
            && (r as usize) < CAP_REMAT_MAX
        {
            let ri = r as usize;
            if self.cap_scan_pos < self.cap_first_use[ri] {
                self.cap_first_use[ri] = self.cap_scan_pos;
            }
        }
        Ok(())
    }

    fn mark_cap_read_list(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut at: u32,
    ) -> Result<(), Error> {
        while at != NO_NODE {
            self.mark_cap_read_in(system, nodes, at)?;
            at = nodes.get(system, at)?.next;
        }
        Ok(())
    }

    fn note_cap_remat(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        h: &cap_common::lisp::node::Node,
    ) -> Result<(), Error> {
        if h.text_length > 24 {
            return Ok(());
        }
        let mut ht = [0u8; 24];
        let hl = nodes.text(system, h, &mut ht)?;
        let head = &ht[..hl];
        if head == b"loc" {
            return Ok(());
        }
        self.cap_scan_pos = self.cap_scan_pos.saturating_add(1);
        if head == b"label" {
            self.last_slot_addr_len = 0;
            self.cap_scan_bb = self.cap_scan_bb.saturating_add(1);
            return Ok(());
        }
        if head == b"addr" {
            self.last_slot_addr_len = 0;
            let dest_idx = h.next;
            if dest_idx == NO_NODE {
                return Ok(());
            }
            let dest = nodes.get(system, dest_idx)?;
            if dest.kind != Kind::Symbol || dest.text_length > 12 {
                return Ok(());
            }
            let mut dt = [0u8; 12];
            let dn = nodes.text(system, &dest, &mut dt)?;
            let place_idx = dest.next;
            self.mark_cap_read_list(system, nodes, place_idx)?;
            let mut ok_slot = false;
            let mut slot_idx = u16::MAX;
            let mut slot_off = 0i64;
            if place_idx != NO_NODE {
                let place = nodes.get(system, place_idx)?;
                if place.kind == Kind::List && place.first != NO_NODE {
                    let pk = nodes.get(system, place.first)?;
                    if nodes.is(system, &pk, b"slot")? && pk.next != NO_NODE {
                        let sname_n = nodes.get(system, pk.next)?;
                        if sname_n.text_length <= SLOT_NAME as u64 {
                            let mut sn = [0u8; SLOT_NAME];
                            let sl = nodes.text(system, &sname_n, &mut sn)?;
                            if let Some(si) = self.frame.find_index(&sn[..sl]) {
                                let extra = if sname_n.next != NO_NODE {
                                    let en = nodes.get(system, sname_n.next)?;
                                    if en.kind == Kind::Integer {
                                        en.value as i64
                                    } else {
                                        0
                                    }
                                } else {
                                    0
                                };
                                ok_slot = true;
                                slot_idx = si;
                                slot_off = extra;
                            }
                        }
                    }
                }
            }
            match virtual_register(&dt[..dn]) {
                Some(Virtual::Capability(v)) if v > 0 && (v as usize) < CAP_REMAT_MAX => {
                    let r = v as usize;
                    self.cap_write_count[r] = self.cap_write_count[r].saturating_add(1);
                    self.cap_def_pos[r] = self.cap_scan_pos;
                    self.cap_def_bb[r] = self.cap_scan_bb;
                    if ok_slot && self.cap_remat_state[r] == 0 {
                        self.cap_remat_state[r] = 1;
                        self.cap_remat_slot[r] = slot_idx;
                        self.cap_remat_off[r] = slot_off;
                        self.cap_remat_bounds[r] = -1;
                        if dn <= 12 {
                            self.last_slot_addr_reg[..dn].copy_from_slice(&dt[..dn]);
                            self.last_slot_addr_len = dn;
                            self.last_slot_addr_slot = slot_idx;
                            self.last_slot_addr_off = slot_off;
                        }
                    } else {
                        self.cap_remat_state[r] = 2;
                    }
                }
                None if ok_slot && dn <= 12 => {
                    self.last_slot_addr_reg[..dn].copy_from_slice(&dt[..dn]);
                    self.last_slot_addr_len = dn;
                    self.last_slot_addr_slot = slot_idx;
                    self.last_slot_addr_off = slot_off;
                }
                _ => {}
            }
            return Ok(());
        }
        if head == b"csetboundsimm" && self.last_slot_addr_len > 0 {
            let prev_len = self.last_slot_addr_len;
            let prev_reg = self.last_slot_addr_reg;
            let prev_slot = self.last_slot_addr_slot;
            let prev_off = self.last_slot_addr_off;
            self.last_slot_addr_len = 0;
            let dest_idx = h.next;
            if dest_idx != NO_NODE {
                let dest = nodes.get(system, dest_idx)?;
                if dest.kind == Kind::Symbol && dest.text_length <= 12 {
                    let mut dt = [0u8; 12];
                    let dn = nodes.text(system, &dest, &mut dt)?;
                    if let Some(Virtual::Capability(v)) = virtual_register(&dt[..dn])
                        && v > 0
                        && (v as usize) < CAP_REMAT_MAX
                    {
                        let r = v as usize;
                        let src_idx = dest.next;
                        self.mark_cap_read_list(system, nodes, src_idx)?;
                        let mut matched = false;
                        let mut bounds = -1i32;
                        if src_idx != NO_NODE {
                            let src = nodes.get(system, src_idx)?;
                            if src.kind == Kind::Symbol
                                && src.text_length as usize == prev_len
                                && src.next != NO_NODE
                            {
                                let mut st = [0u8; 12];
                                let sn = nodes.text(system, &src, &mut st)?;
                                let imm = nodes.get(system, src.next)?;
                                if sn == prev_len
                                    && st[..sn] == prev_reg[..prev_len]
                                    && imm.kind == Kind::Integer
                                    && imm.value <= 2047
                                {
                                    matched = true;
                                    bounds = imm.value as i32;
                                }
                            }
                        }
                        self.cap_write_count[r] = self.cap_write_count[r].saturating_add(1);
                        self.cap_def_pos[r] = self.cap_scan_pos;
                        self.cap_def_bb[r] = self.cap_scan_bb;
                        if matched && self.cap_remat_state[r] == 0 {
                            self.cap_remat_state[r] = 1;
                            self.cap_remat_slot[r] = prev_slot;
                            self.cap_remat_off[r] = prev_off;
                            self.cap_remat_bounds[r] = bounds;
                        } else {
                            self.cap_remat_state[r] = 2;
                        }
                        return Ok(());
                    }
                }
            }
        }
        self.last_slot_addr_len = 0;
        if head == b"cmove" && h.next != NO_NODE {
            let dest_idx = h.next;
            let src_idx = nodes.get(system, dest_idx)?.next;
            if src_idx != NO_NODE && nodes.get(system, src_idx)?.next == NO_NODE {
                let dest = nodes.get(system, dest_idx)?;
                let src = nodes.get(system, src_idx)?;
                if dest.kind == Kind::Symbol
                    && dest.text_length <= 12
                    && src.kind == Kind::Symbol
                    && src.text_length <= 12
                {
                    let mut dt = [0u8; 12];
                    let dn = nodes.text(system, &dest, &mut dt)?;
                    let mut st = [0u8; 12];
                    let sn = nodes.text(system, &src, &mut st)?;
                    self.mark_cap_read_in(system, nodes, src_idx)?;
                    if let (Some(Virtual::Capability(bv)), Some(Virtual::Capability(av))) =
                        (virtual_register(&dt[..dn]), virtual_register(&st[..sn]))
                        && bv > 0
                        && (bv as usize) < CAP_REMAT_MAX
                        && av > 0
                        && (av as usize) < CAP_REMAT_MAX
                        && bv != av
                    {
                        let b = bv as usize;
                        let a = av as usize;
                        if self.cap_write_count[b] == 0 && self.cap_write_count[a] == 1 {
                            self.cap_alias_src[b] = a as u8;
                        }
                        self.cap_remat_state[b] = 2;
                        self.cap_write_count[b] = self.cap_write_count[b].saturating_add(1);
                        self.cap_def_pos[b] = self.cap_scan_pos;
                        self.cap_def_bb[b] = self.cap_scan_bb;
                        return Ok(());
                    }
                }
            }
        }
        if head == b"call" {
            let name_idx = h.next;
            if name_idx != NO_NODE {
                self.mark_cap_read_in(system, nodes, name_idx)?;
                let args_idx = nodes.get(system, name_idx)?.next;
                if args_idx != NO_NODE {
                    self.mark_cap_read_in(system, nodes, args_idx)?;
                    let res_idx = nodes.get(system, args_idx)?.next;
                    if res_idx != NO_NODE {
                        self.mark_cap_written_in(system, nodes, res_idx)?;
                    }
                }
            }
            return Ok(());
        }
        if head == b"asm-operands" || head == b"asm-text" {
            self.mark_cap_read_list(system, nodes, h.next)?;
            return self.mark_cap_written_in(system, nodes, 0);
        }
        let is_ctrl = head == b"jal"
            || head == b"cjal"
            || head == b"jalr"
            || head == b"cjalr"
            || head == b"cjr"
            || head == b"jr"
            || head == b"return"
            || head == b"jump-table"
            || head == b"trap"
            || head.starts_with(b"b");
        if head == b"sc"
            || head == b"sd"
            || head == b"sw"
            || head == b"sh"
            || head == b"sb"
            || head == b"sy"
            || head == b"fsd"
            || head == b"fsw"
            || is_ctrl
            || head == b"param"
            || head == b"slot"
            || head == b"result"
            || head == b"scope-push"
            || head == b"scope-pop"
            || head == b"tagbody"
        {
            self.mark_cap_read_list(system, nodes, h.next)?;
            if is_ctrl {
                self.cap_scan_bb = self.cap_scan_bb.saturating_add(1);
            }
            return Ok(());
        }
        if h.next != NO_NODE {
            let rest = nodes.get(system, h.next)?.next;
            self.mark_cap_read_list(system, nodes, rest)?;
            self.mark_cap_written_in(system, nodes, h.next)?;
        }
        Ok(())
    }

    fn flat_fields(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        offsets: bool,
        fields: &mut Fields,
    ) -> Result<(), Error> {
        let list = nodes.get(system, index)?;
        let mut at = nodes.get(system, list.first)?.next;
        while at != NO_NODE {
            let f = nodes.get(system, at)?;
            let head = nodes.get(system, f.first)?;
            let float = nodes.is(system, &head, b"float")?;
            let cap = nodes.is(system, &head, b"cap")?;
            let a = nodes.get(system, head.next)?;
            let (offset, size) = if offsets && a.next != NO_NODE {
                (a.value as u64, nodes.get(system, a.next)?.value as u64)
            } else {
                (0, a.value as u64)
            };
            if fields.add(float, offset, size) && cap {
                fields.field[fields.count - 1].cap = true;
            }
            at = f.next;
        }
        Ok(())
    }

    fn scan(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        line_is_addr: bool,
    ) -> Result<(), Error> {
        let node = nodes.get(system, index)?;
        if node.kind == Kind::List {
            if index != 0 && node.first != NO_NODE {
                let first = nodes.get(system, node.first)?;
                if nodes.is(system, &first, b"slot")? && first.next != NO_NODE {
                    let sname_n = nodes.get(system, first.next)?;
                    if sname_n.kind == Kind::Symbol && sname_n.text_length <= SLOT_NAME as u64 {
                        let mut sn = [0u8; SLOT_NAME];
                        let sl = nodes.text(system, &sname_n, &mut sn)?;
                        self.frame.note_use(&sn[..sl], self.note_line, line_is_addr);
                    }
                }
            }
            let mut at = node.first;
            while at != NO_NODE {
                self.scan(system, nodes, at, line_is_addr)?;
                at = nodes.get(system, at)?.next;
            }
            return Ok(());
        }
        if node.kind != Kind::Symbol || node.text_length > 12 {
            return Ok(());
        }
        let mut t = [0u8; 12];
        let n = nodes.text(system, &node, &mut t)?;
        if self.xlen == 4 && &t[..n] == b"float" {
            self.frame.transfer = true;
        }
        match virtual_register(&t[..n]) {
            Some(Virtual::Integer(r)) if r > self.frame.integers => self.frame.integers = r,
            Some(Virtual::Capability(r)) if r > self.frame.capabilities => {
                self.frame.capabilities = r
            }
            Some(Virtual::Vector(r)) if r > self.frame.vectors => self.frame.vectors = r,
            _ => {}
        }
        Ok(())
    }

    fn call_stack(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: u32,
    ) -> Result<u64, Error> {
        let args = nodes.get(system, name)?.next;
        if args == NO_NODE {
            return Ok(0);
        }
        let mut c = Convention::new(self.arguments, self.xlen);
        let mut at = nodes.get(system, args)?.first;
        while at != NO_NODE {
            let a = nodes.get(system, at)?;
            let head = nodes.get(system, a.first)?;
            let last = nodes.get(system, a.last)?;
            let is_va = self.purecap && a.children >= 2 && nodes.is(system, &last, b"va")?;
            if is_va {
                c.force_stack();
            }
            if nodes.is(system, &head, b"float")? {
                c.float();
            } else if nodes.is(system, &head, b"flat")? {
                let mut f = head.next;
                while f != NO_NODE {
                    let field = nodes.get(system, f)?;
                    if field.kind != Kind::List {
                        f = field.next;
                        continue;
                    }
                    let fh = nodes.get(system, field.first)?;
                    if nodes.is(system, &fh, b"float")? {
                        c.float();
                    } else if nodes.is(system, &fh, b"cap")? {
                        c.capability(self.cap);
                    } else {
                        c.argument();
                    }
                    f = field.next;
                }
            } else if nodes.is(system, &head, b"cap")? {
                c.capability(self.cap);
            } else if nodes.is(system, &head, b"pair")? {
                let mut align = self.xlen;
                let mut child = head.next;
                let mut idx = 1u32;
                while child != NO_NODE {
                    let cn = nodes.get(system, child)?;
                    if idx == 3 && cn.kind == Kind::Integer {
                        align = cn.value as u64;
                    } else if idx == 4 && nodes.is(system, &cn, b"even")? {
                        c.even();
                    }
                    child = cn.next;
                    idx += 1;
                }
                c.pair(align);
            } else {
                c.argument();
            }
            at = a.next;
        }
        Ok(c.stack)
    }

    fn prepare_varargs(&mut self) {
        self.vararg_first_reg = self.arguments;
        self.vararg_fixed_stack = 0;
        self.frame.vararg_save = 0;
        if !self.attrs.variadic {
            return;
        }
        let mut c = Convention::new(self.arguments, self.xlen);
        let mut i = 0;
        while i < self.param_count {
            let p = self.params[i];
            match p.class {
                Class::Nothing => {}
                Class::Integer => {
                    let _ = c.argument();
                }
                Class::Pair => {
                    let _ = c.pair(p.align);
                }
                Class::Capability => {
                    let _ = c.capability(self.cap);
                }
                Class::Float => {
                    let _ = c.float();
                }
                Class::Flat => {
                    let mut k = 0;
                    while k < p.fields.count {
                        let f = p.fields.field[k];
                        if f.float {
                            let _ = c.float();
                        } else if f.cap {
                            let _ = c.capability(self.cap);
                        } else {
                            let _ = c.argument();
                        }
                        k += 1;
                    }
                }
            }
            i += 1;
        }
        self.vararg_fixed_stack = c.stack;
        if !self.purecap && c.used() < self.arguments {
            self.vararg_first_reg = c.used();
            self.frame.vararg_save = ((self.arguments - c.used()) as u64) * self.xlen;
        }
    }

    fn begin_body(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
    ) -> Result<(), Error> {
        self.prepare_varargs();
        self.frame
            .pack_slots(&self.note_loops[..self.note_loop_count], self.note_line);
        let mut rr = 1usize;
        while rr < CAP_REMAT_MAX {
            if self.cap_remat_state[rr] == 1 && self.cap_remat_slot[rr] != u16::MAX {
                self.cap_remat_off[rr] =
                    self.frame.offset_of(self.cap_remat_slot[rr]) as i64 + self.cap_remat_off[rr];
            }
            rr += 1;
        }
        let emit_kcov = self.sanitize_cov_trace_pc
            && !self.attrs.naked
            && !self.attrs.no_sanitize
            && !self.attrs.no_sanitize_cov;
        if emit_kcov {
            self.frame.has_call = true;
        }
        let saved = self.saved();
        self.frame.save_restore = self.save_restore
            && !self.shadow_call_stack
            && !self.attrs.naked
            && !self.attrs.no_sanitize
            && self.attrs.interrupts == 0
            && !self.attrs.entry
            && !self.attrs.callback
            && !self.attrs.libcall;
        let align_check = if self.cap > self.frame.align {
            self.cap
        } else {
            self.frame.align
        };
        let realigned_check = align_check > self.entry;
        if self.cheriot
            && !self.frame.dynamic_sp
            && !realigned_check
            && self.frame.capabilities > 0
            && (self.frame.capabilities as usize) < CAP_REMAT_MAX
        {
            let mut pass = 0u8;
            while pass < 4 {
                let mut r = 1usize;
                while r <= self.frame.capabilities as usize {
                    if self.cap_remat_state[r] == 2
                        && self.cap_write_count[r] == 1
                        && self.cap_alias_src[r] != 0
                    {
                        let s = self.cap_alias_src[r] as usize;
                        let same_bb_ok = self.cap_def_bb[s] == self.cap_def_bb[r]
                            && self.cap_def_pos[s] < self.cap_def_pos[r]
                            && self.cap_first_use[r] > self.cap_def_pos[r];
                        let entry_ok =
                            self.cap_def_bb[s] == 0 && self.cap_def_pos[s] < self.cap_def_pos[r];
                        if self.cap_write_count[s] == 1 && (entry_ok || same_bb_ok) {
                            if self.cap_remat_state[s] == 1 {
                                self.cap_remat_state[r] = 1;
                                self.cap_remat_off[r] = self.cap_remat_off[s];
                                self.cap_remat_bounds[r] = self.cap_remat_bounds[s];
                            } else if self.cap_remat_state[s] == 3 {
                                self.cap_alias_src[r] = self.cap_alias_src[s];
                                self.cap_remat_state[r] = 3;
                            } else if self.cap_remat_state[s] == 2 {
                                self.cap_remat_state[r] = 3;
                            }
                        }
                    }
                    r += 1;
                }
                pass += 1;
            }
            let mut new_caps = 0u32;
            let mut r = 1u32;
            while r <= self.frame.capabilities {
                let st = self.cap_remat_state[r as usize];
                if st == 1 || st == 3 {
                    self.cap_compact_map[r as usize] = 0;
                } else {
                    new_caps += 1;
                    self.cap_compact_map[r as usize] = new_caps;
                }
                r += 1;
            }
            r = 1;
            while r <= self.frame.capabilities {
                if self.cap_remat_state[r as usize] == 3 {
                    let s = self.cap_alias_src[r as usize] as usize;
                    self.cap_compact_map[r as usize] = self.cap_compact_map[s];
                }
                r += 1;
            }
            self.frame.capabilities = new_caps;
        } else {
            self.cap_remat_state = [0; CAP_REMAT_MAX];
            self.cap_compact_map = [0; CAP_REMAT_MAX];
        }
        self.layout = self
            .frame
            .size(self.xlen, self.cap, saved, self.flen, self.entry);
        if self.frame.vectors > 31 {
            report.bare(
                system,
                b"F004",
                b"not emitted: a function using more than 31 vector registers",
            );
        }
        let mut name = [0u8; NAME_BYTES];
        self.sp_cache_clear();
        let nl = self.name_length;
        name[..nl].copy_from_slice(&self.name[..nl]);
        let name = &name[..nl];
        let a = self.attrs;
        if a.section_length > 0 {
            self.section = SECTION_OWN;
            self.emitter.open(system, out)?;
            self.emitter.atom(system, out, b".section")?;
            self.emitter
                .text(system, out, &a.section[..a.section_length])?;
            self.emitter.open_map(system, out)?;
            self.emitter.atom(system, out, b":flags")?;
            self.emitter.text(system, out, b"ax")?;
            self.emitter.close(system, out)?;
            self.emitter.close(system, out)?;
        } else if self.cheriot && (a.entry || a.callback || a.libcall) {
            if self.function_sections {
                self.own_section(system, out, b".compartment_entries.", name, b"ax", false)?;
            } else {
                self.section = SECTION_OWN;
                self.emitter.open(system, out)?;
                self.emitter.atom(system, out, b".section")?;
                self.emitter.text(system, out, b".compartment_entries")?;
                self.emitter.open_map(system, out)?;
                self.emitter.atom(system, out, b":flags")?;
                self.emitter.text(system, out, b"ax")?;
                self.emitter.close(system, out)?;
                self.emitter.close(system, out)?;
            }
        } else if self.function_sections {
            self.own_section(system, out, b".text.", name, b"ax", false)?;
        } else if self.cheriot {
            self.section = SECTION_OWN;
            self.emitter.open(system, out)?;
            self.emitter.atom(system, out, b".section")?;
            self.emitter.text(system, out, b".text.functions")?;
            self.emitter.open_map(system, out)?;
            self.emitter.atom(system, out, b":flags")?;
            self.emitter.text(system, out, b"ax")?;
            self.emitter.close(system, out)?;
            self.emitter.close(system, out)?;
        } else {
            self.section(system, out, TEXT)?;
        }
        a.linkage(self, system, out, name)?;
        self.instruction(system, out, &[b".type", name, b"function"])?;
        let mut min_log = 2u32;
        if self.min_function_alignment > 0 {
            let mut l = 0u32;
            while l < 12 && (1u64 << l) < self.min_function_alignment {
                l += 1;
            }
            if l > min_log {
                min_log = l;
            }
        }
        let mut align = Key::new();
        align.number(a.align_log(min_log) as u128, false);
        self.instruction(system, out, &[b".align", align.get()])?;
        if self.sanitize_kcfi && !a.naked && !a.no_sanitize {
            let mut h: u32 = 2166136261;
            let mut hi = 0;
            while hi < name.len() {
                h ^= name[hi] as u32;
                h = h.wrapping_mul(16777619);
                hi += 1;
            }
            if h == 0 {
                h = 1;
            }
            let mut hk = Key::new();
            hk.number(h as u128, false);
            self.instruction(system, out, &[b".word", hk.get()])?;
        }
        let emit_patch =
            self.patchable_total > 0 && !a.naked && !a.no_instrument && !a.no_patchable;
        if emit_patch {
            let mut plabel = Key::new();
            plabel.put(b".Lpatch.").put(name);
            self.label(system, out, plabel.get())?;
            let mut pi = 0u32;
            while pi < self.patchable_before {
                if self.rvc {
                    self.instruction(system, out, &[b"c.nop"])?;
                } else {
                    self.instruction(system, out, &[b"addi", b"zero", b"zero", b"0"])?;
                }
                pi += 1;
            }
            self.emitter.open(system, out)?;
            self.emitter.atom(system, out, b".pushsection")?;
            self.emitter
                .text(system, out, b"__patchable_function_entries")?;
            self.emitter.open_map(system, out)?;
            self.emitter.atom(system, out, b":flags")?;
            self.emitter.text(system, out, b"aw")?;
            self.emitter.atom(system, out, b":type")?;
            self.emitter.text(system, out, b"progbits")?;
            self.emitter.close(system, out)?;
            self.emitter.close(system, out)?;
            let dir: &[u8] = if self.xlen == 8 { b".dword" } else { b".word" };
            self.instruction(system, out, &[dir, plabel.get()])?;
            self.instruction(system, out, &[b".popsection"])?;
        }
        self.label(system, out, name)?;
        if emit_patch {
            let mut pi = self.patchable_before;
            while pi < self.patchable_total {
                if self.rvc {
                    self.instruction(system, out, &[b"c.nop"])?;
                } else {
                    self.instruction(system, out, &[b"addi", b"zero", b"zero", b"0"])?;
                }
                pi += 1;
            }
        }
        if self.has_cfi {
            self.instruction(system, out, &[b".cfi_startproc"])?;
        }
        if a.naked {
            return Ok(());
        }
        self.prologue(system, out)?;
        if self.has_cfi {
            let mut fk = Key::new();
            fk.number(self.layout.size as u128, false);
            self.instruction(system, out, &[b".cfi_def_cfa_offset", fk.get()])?;
            let ra_off = (self.layout.size as i128) - (self.layout.ra as i128);
            let mut rk = Key::new();
            rk.number(ra_off.unsigned_abs(), ra_off < 0);
            self.instruction(system, out, &[b".cfi_offset", b"ra", rk.get()])?;
        }
        self.parameters(system, out)?;
        if emit_kcov {
            let step = self.saved();
            let count = self.arguments as u64;
            let bytes = ((count * step) + 15) & !15;
            let store = self.save_store();
            let load = self.save_load();
            self.move_sp(system, out, -(bytes as i128))?;
            let mut k = 0usize;
            while k < self.arguments {
                let reg = Register::argument(k).name();
                self.memory(system, out, store, reg, b"sp", (k as u64 * step) as i128)?;
                k += 1;
            }
            self.call(system, out, b"__sanitizer_cov_trace_pc")?;
            let mut k = 0usize;
            while k < self.arguments {
                let reg = Register::argument(k).name();
                self.memory(system, out, load, reg, b"sp", (k as u64 * step) as i128)?;
                k += 1;
            }
            self.move_sp(system, out, bytes as i128)?;
        }
        Ok(())
    }

    fn end_body(&mut self, system: &mut System, out: &mut Output) -> Result<(), Error> {
        let mut name = [0u8; NAME_BYTES];
        self.sp_cache_clear();
        let nl = self.name_length;
        name[..nl].copy_from_slice(&self.name[..nl]);
        let name = &name[..nl];
        let mut ret = Key::new();
        ret.put(b".L").put(name).put(b".ret");
        self.label(system, out, ret.get())?;
        if !self.attrs.naked {
            self.epilogue(system, out)?;
        }
        if self.has_cfi {
            self.instruction(system, out, &[b".cfi_endproc"])?;
        }
        self.size_here(system, out, name)
    }

    pub(crate) fn frame_base(&self) -> &'static [u8] {
        if self.layout.dynamic_sp { b"s0" } else { b"sp" }
    }

    fn prologue(&mut self, system: &mut System, out: &mut Output) -> Result<(), Error> {
        let l = self.layout;
        if self.shadow_call_stack && l.save_ra && !self.attrs.no_sanitize {
            let store = self.save_store();
            let step = self.saved() as i128;
            let addi = self.flavoured(b"addi");
            self.memory(system, out, store, b"ra", b"gp", 0)?;
            self.immediate(system, out, addi, b"gp", b"gp", step)?;
        }
        if l.size == 0 {
            return Ok(());
        }
        if l.millicode_bytes > 0 && l.millicode_id != u8::MAX {
            let jal = self.flavoured(b"jal");
            let mut sym = Key::new();
            sym.put(b"__riscv_save_")
                .number(l.millicode_id as u128, false);
            self.instruction(system, out, &[jal, b"t0", sym.get()])?;
            if l.extra_frame > 0 {
                self.move_sp(system, out, -(l.extra_frame as i128))?;
            }
            return Ok(());
        }
        let store = self.save_store();
        if !l.realigned {
            self.move_sp(system, out, -(l.size as i128))?;
            if l.save_ra {
                self.frame_access(system, out, store, b"ra", b"sp", l.ra, Register::SPARE)?;
            }
            if l.dynamic_sp {
                self.frame_access(system, out, store, b"s0", b"sp", l.s0, Register::SPARE)?;
            }
            self.callee_saves(system, out, true)?;
            self.float_callee_saves(system, out, true)?;
            if l.dynamic_sp {
                self.pointer_move(system, out, b"s0", b"sp")?;
            }
            return self.vararg_saves(system, out);
        }
        let spare = Register::T2.name();
        self.pointer_move(system, out, spare, b"sp")?;
        self.move_sp(system, out, -(l.size as i128))?;
        let mask = -(l.align as i128);
        let s = Register::SPARE.name();
        if self.purecap {
            self.immediate(system, out, b"addi", s, b"sp", 0)?;
            if fits12(mask) {
                self.immediate(system, out, b"andi", s, s, mask)?;
            } else {
                let shift = l.align.trailing_zeros() as i128;
                self.immediate(system, out, b"srli", s, s, shift)?;
                self.immediate(system, out, b"slli", s, s, shift)?;
            }
            let set = self.set_address();
            self.instruction(system, out, &[set, b"sp", b"sp", s])?;
        } else if fits12(mask) {
            self.immediate(system, out, b"andi", b"sp", b"sp", mask)?;
        } else {
            let shift = l.align.trailing_zeros() as i128;
            self.immediate(system, out, b"srli", b"sp", b"sp", shift)?;
            self.immediate(system, out, b"slli", b"sp", b"sp", shift)?;
        }
        if l.save_ra {
            self.frame_access(system, out, store, b"ra", b"sp", l.ra, Register::SPARE)?;
        }
        self.frame_access(system, out, store, b"s0", b"sp", l.s0, Register::SPARE)?;
        self.callee_saves(system, out, true)?;
        self.float_callee_saves(system, out, true)?;
        self.pointer_move(system, out, b"s0", spare)?;
        self.vararg_saves(system, out)
    }

    fn vararg_saves(&mut self, system: &mut System, out: &mut Output) -> Result<(), Error> {
        if self.frame.vararg_save == 0 {
            return Ok(());
        }
        let op = self.store_word();
        let mut k = self.vararg_first_reg;
        if self.layout.realigned {
            let mut off = -(self.frame.vararg_save as i64);
            while k < self.arguments {
                let reg = Register::argument(k).name();
                self.immediate(system, out, op, reg, b"s0", off as i128)?;
                off += self.xlen as i64;
                k += 1;
            }
        } else {
            let base = self.frame_base();
            let mut off = self.layout.size - self.frame.vararg_save;
            while k < self.arguments {
                let reg = Register::argument(k).name();
                self.frame_access(system, out, op, reg, base, off, Register::SPARE)?;
                off += self.xlen;
                k += 1;
            }
        }
        Ok(())
    }

    fn callee_saves(
        &mut self,
        system: &mut System,
        out: &mut Output,
        save: bool,
    ) -> Result<(), Error> {
        let unit = if self.cap != 0 {
            self.cap
        } else {
            self.saved()
        };
        let op = if self.cap != 0 {
            if save {
                self.cap_store()
            } else {
                self.cap_load()
            }
        } else if save {
            self.save_store()
        } else {
            self.save_load()
        };
        let mut at = self.layout.callee;
        let mut k = 0;
        while k < 11 {
            if self.frame.callee & (1 << k) != 0 {
                self.frame_access(
                    system,
                    out,
                    op,
                    integer_name(CALLEE_SAVED[k]),
                    b"sp",
                    at,
                    Register::SPARE,
                )?;
                at += unit;
            }
            k += 1;
        }
        if !self.layout.realigned && !self.layout.dynamic_sp && self.frame.callee & (1 << 11) != 0 {
            self.frame_access(system, out, op, b"s0", b"sp", at, Register::SPARE)?;
        }
        Ok(())
    }

    fn float_callee_saves(
        &mut self,
        system: &mut System,
        out: &mut Output,
        save: bool,
    ) -> Result<(), Error> {
        if self.frame.float_callee == 0 {
            return Ok(());
        }
        let unit = if self.flen != 0 { self.flen } else { 8 };
        let op = if save {
            Emit::float_store(unit)
        } else {
            Emit::float_load(unit)
        };
        let mut at = self.layout.float_callee;
        let mut k = 0;
        while k < 12 {
            if self.frame.float_callee & (1 << k) != 0 {
                self.frame_access(
                    system,
                    out,
                    op,
                    float_name(FLOAT_CALLEE_SAVED[k]),
                    b"sp",
                    at,
                    Register::SPARE,
                )?;
                at += unit;
            }
            k += 1;
        }
        Ok(())
    }

    fn epilogue_no_ret(&mut self, system: &mut System, out: &mut Output) -> Result<(), Error> {
        let l = self.layout;
        if l.size > 0 {
            let load = self.save_load();
            if l.dynamic_sp && !l.realigned {
                self.pointer_move(system, out, b"sp", b"s0")?;
            }
            if l.save_ra {
                self.frame_access(system, out, load, b"ra", b"sp", l.ra, Register::SPARE)?;
            }
            self.callee_saves(system, out, false)?;
            self.float_callee_saves(system, out, false)?;
            if l.realigned {
                let spare = Register::T2.name();
                self.pointer_move(system, out, spare, b"s0")?;
                self.frame_access(system, out, load, b"s0", b"sp", l.s0, Register::SPARE)?;
                self.pointer_move(system, out, b"sp", spare)?;
            } else {
                if l.dynamic_sp {
                    self.frame_access(system, out, load, b"s0", b"sp", l.s0, Register::SPARE)?;
                }
                self.move_sp(system, out, l.size as i128)?;
            }
        }
        if self.shadow_call_stack && l.save_ra && !self.attrs.no_sanitize {
            let load = self.save_load();
            let step = self.saved() as i128;
            let addi = self.flavoured(b"addi");
            self.memory(system, out, load, b"ra", b"gp", -step)?;
            self.immediate(system, out, addi, b"gp", b"gp", -step)?;
        }
        Ok(())
    }

    fn epilogue(&mut self, system: &mut System, out: &mut Output) -> Result<(), Error> {
        let l = self.layout;
        if l.millicode_bytes > 0 && l.millicode_id != u8::MAX {
            if l.extra_frame > 0 {
                self.move_sp(system, out, l.extra_frame as i128)?;
            }
            let jal = self.flavoured(b"jal");
            let mut sym = Key::new();
            sym.put(b"__riscv_restore_")
                .number(l.millicode_id as u128, false);
            return self.instruction(system, out, &[jal, b"zero", sym.get()]);
        }
        self.epilogue_no_ret(system, out)?;
        let jalr = self.flavoured(b"jalr");
        self.immediate(system, out, jalr, b"zero", b"ra", 0)
    }

    fn incoming(&self) -> (&'static [u8], u64) {
        if let Some(c) = self.compartment_incoming() {
            return c;
        }
        if self.layout.realigned {
            (b"s0", 0)
        } else {
            (self.frame_base(), self.layout.size)
        }
    }

    fn parameters(&mut self, system: &mut System, out: &mut Output) -> Result<(), Error> {
        let mut c = Convention::new(self.arguments, self.xlen);
        let mut i = 0;
        while i < self.param_count {
            let p = self.params[i];
            let at = self.layout.named + p.at;
            match p.class {
                Class::Nothing => {}
                Class::Integer => {
                    let place = c.argument();
                    if p.size != 0 {
                        let op = self.store_sized(p.size);
                        let load = self.load_word();
                        self.take_word(system, out, place, load, op, at)?;
                    }
                }
                Class::Pair => {
                    let (low, high) = c.pair(p.align);
                    let op = self.store_word();
                    let load = self.load_word();
                    self.take_word(system, out, low, load, op, at)?;
                    self.take_word(system, out, high, load, op, at + self.xlen)?;
                }
                Class::Capability => {
                    let place = c.capability(self.cap);
                    if p.size != 0 {
                        let op = self.cap_store();
                        let load = self.cap_load();
                        self.take_word(system, out, place, load, op, at)?;
                    }
                }
                Class::Float => {
                    let fa = float_register(c.float());
                    let op = Emit::float_store(p.size);
                    let base = self.frame_base();
                    self.frame_access(system, out, op, fa, base, at, Register::SPARE)?;
                }
                Class::Flat => {
                    let mut k = 0;
                    while k < p.fields.count {
                        let f = p.fields.field[k];
                        if f.float {
                            let fa = float_register(c.float());
                            if p.size != 0 {
                                let op = Emit::float_store(f.size);
                                let to = at + f.offset;
                                let base = self.frame_base();
                                self.frame_access(system, out, op, fa, base, to, Register::SPARE)?;
                            }
                        } else if f.cap {
                            let place = c.capability(self.cap);
                            if p.size != 0 {
                                let op = self.cap_store();
                                let load = self.cap_load();
                                self.take_word(system, out, place, load, op, at + f.offset)?;
                            }
                        } else {
                            let place = c.argument();
                            if p.size != 0 {
                                let op = self.store_sized(f.size);
                                let load = self.load_word();
                                self.take_word(system, out, place, load, op, at + f.offset)?;
                            }
                        }
                        k += 1;
                    }
                }
            }
            i += 1;
        }
        self.entry_registers = if c.stack > 0 { 7 } else { c.used() as u64 };
        Ok(())
    }

    fn take_word(
        &mut self,
        system: &mut System,
        out: &mut Output,
        place: Place,
        load: &[u8],
        op: &[u8],
        at: u64,
    ) -> Result<(), Error> {
        let reg = match place {
            Place::Register(k) => Register::argument(k),
            Place::Stack(s) => {
                let (base, first) = self.incoming();
                let r = Register::T2;
                self.frame_access(system, out, load, r.name(), base, first + s, r)?;
                r
            }
        };
        let base = self.frame_base();
        self.frame_access(system, out, op, reg.name(), base, at, Register::SPARE)
    }

    pub(crate) fn statement(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
        line: &Line,
        is_last: bool,
    ) -> Result<(), Error> {
        self.sources = 0;
        let h = line.head();
        match h {
            b"param" | b"slot" | b"result" | b"scope-push" | b"scope-pop" => Ok(()),
            b"label" => self.instruction(system, out, &[b"label", line.text(line.child(0, 1))]),
            b"loc" => self.loc_line(system, out, line),
            b"li" => {
                let value = match integer(line.text(line.child(0, 2))) {
                    Some(v) => v,
                    None => {
                        report.bare(
                            system,
                            b"F004",
                            b"not emitted: `li` of a value that is not an integer",
                        );
                        return Ok(());
                    }
                };
                let dest = line.child(0, 1);
                self.result_into(system, out, report, line.text(dest), value)
            }
            b"addr" => self.address(system, out, report, line),
            b"va-start-ptr" => {
                let dest = line.text(line.child(0, 1));
                let (base, offset): (&[u8], i64) = if self.frame.vararg_save > 0 {
                    if self.layout.realigned {
                        (b"s0", -(self.frame.vararg_save as i64))
                    } else {
                        (
                            self.frame_base(),
                            (self.layout.size - self.frame.vararg_save) as i64,
                        )
                    }
                } else {
                    let (b, o) = self.incoming();
                    (b, (o + self.vararg_fixed_stack) as i64)
                };
                let (n, is_cap, r): (u32, bool, &[u8]) = match virtual_register(dest) {
                    Some(Virtual::Capability(n)) => (n, true, Register::RESULT.name()),
                    Some(Virtual::Integer(n)) => (n, false, Register::RESULT.name()),
                    _ => (0, self.purecap, dest),
                };
                if offset == 0 {
                    self.pointer_move(system, out, r, base)?;
                } else if fits12(offset as i128) {
                    let addi = self.pointer_addi();
                    self.immediate(system, out, addi, r, base, offset as i128)?;
                } else {
                    self.li(system, out, Register::SPARE.name(), offset as i128)?;
                    let add = self.pointer_add();
                    self.instruction(system, out, &[add, r, base, Register::SPARE.name()])?;
                }
                match virtual_register(dest) {
                    Some(Virtual::Capability(_)) => {
                        self.store_capability(system, out, Register::RESULT, n, Register::SPARE)
                    }
                    Some(Virtual::Integer(_)) => {
                        let _ = is_cap;
                        self.store_integer(system, out, Register::RESULT, n, Register::SPARE)
                    }
                    _ => Ok(()),
                }
            }
            b"return-address" => {
                let dest = line.text(line.child(0, 1));
                let load = self.save_load();
                let base = self.frame_base();
                match virtual_register(dest) {
                    Some(Virtual::Capability(n)) => {
                        if self.layout.save_ra {
                            self.frame_access(
                                system,
                                out,
                                load,
                                Register::RESULT.name(),
                                base,
                                self.layout.ra,
                                Register::SPARE,
                            )?;
                        } else {
                            self.pointer_move(system, out, Register::RESULT.name(), b"ra")?;
                        }
                        self.store_capability(system, out, Register::RESULT, n, Register::SPARE)
                    }
                    Some(Virtual::Integer(n)) => {
                        if self.layout.save_ra {
                            self.frame_access(
                                system,
                                out,
                                load,
                                Register::RESULT.name(),
                                base,
                                self.layout.ra,
                                Register::SPARE,
                            )?;
                        } else {
                            self.pointer_move(system, out, Register::RESULT.name(), b"ra")?;
                        }
                        self.store_integer(system, out, Register::RESULT, n, Register::SPARE)
                    }
                    _ => {
                        if self.layout.save_ra {
                            self.frame_access(
                                system,
                                out,
                                load,
                                dest,
                                base,
                                self.layout.ra,
                                Register::SPARE,
                            )
                        } else {
                            self.pointer_move(system, out, dest, b"ra")
                        }
                    }
                }
            }
            b"call" => self.call_statement(system, out, report, line),
            b"return" => self.return_statement(system, out, report, line, is_last),
            b"cmpxchg.w" | b"cmpxchg.d" | b"cmpxchg.m" | b"cmpxchg.y" | b"cmpxchg.c" => {
                self.sp_cache_clear();
                self.compare_exchange(system, out, report, line)
            }
            b"asm-text" => {
                self.sp_cache_clear();
                self.asm_text(system, out, line)
            }
            b"asm-operands" => {
                self.sp_cache_clear();
                self.asm_operands(system, out, report, line)
            }
            b"vnot.v" => {
                let mut d = Key::new();
                let mut s = Key::new();
                vector_name(line.text(line.child(0, 1)), &mut d);
                vector_name(line.text(line.child(0, 2)), &mut s);
                self.immediate(system, out, b"vxor.vi", d.get(), s.get(), -1)
            }
            b".gcc_except_table_entry" => {
                let lsda = line.text(line.child(0, 1));
                let start = line.text(line.child(0, 2));
                let end = line.text(line.child(0, 3));
                let lpad = line.text(line.child(0, 4));
                self.emitter.open(system, out)?;
                self.emitter.atom(system, out, b".section")?;
                self.emitter.text(system, out, b".gcc_except_table")?;
                self.emitter.open_map(system, out)?;
                self.emitter.atom(system, out, b":flags")?;
                self.emitter.text(system, out, b"a")?;
                self.emitter.close(system, out)?;
                self.emitter.close(system, out)?;
                self.instruction(system, out, &[b".align", b"2"])?;
                self.label(system, out, lsda)?;
                self.instruction(system, out, &[b".byte", b"255", b"255", b"3", b"16"])?;
                let mut diff_len = Key::new();
                diff_len.put(b"(- ").put(end).put(b" ").put(start).put(b")");
                let mut diff_pad = Key::new();
                diff_pad
                    .put(b"(- ")
                    .put(lpad)
                    .put(b" ")
                    .put(start)
                    .put(b")");
                self.instruction(system, out, &[b".word", b"0"])?;
                self.instruction(system, out, &[b".word", diff_len.get()])?;
                self.instruction(system, out, &[b".word", diff_pad.get()])?;
                self.instruction(system, out, &[b".word", b"0"])?;
                self.section = SECTION_OWN;
                self.section(system, out, TEXT)
            }
            _ if h.starts_with(b".cfi_") => {
                self.emitter.open(system, out)?;
                self.emitter.atom(system, out, h)?;
                let mut c = 1;
                while c < line.children(0) {
                    self.emitter
                        .atom(system, out, line.text(line.child(0, c)))?;
                    c += 1;
                }
                self.emitter.close(system, out)
            }
            _ => self.machine(system, out, report, line),
        }
    }

    fn result_into(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
        dest: &[u8],
        value: i128,
    ) -> Result<(), Error> {
        match virtual_register(dest) {
            Some(Virtual::Integer(n)) => {
                self.li(system, out, Register::RESULT.name(), value)?;
                self.store_integer(system, out, Register::RESULT, n, Register::SPARE)
            }
            Some(_) => {
                report.bare(
                    system,
                    b"F004",
                    b"not emitted: `li` into a capability or vector register",
                );
                Ok(())
            }
            None => self.li(system, out, dest, value),
        }
    }

    fn address(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
        line: &Line,
    ) -> Result<(), Error> {
        let dest = line.text(line.child(0, 1));
        let (n, capability, r): (u32, bool, &[u8]) = match virtual_register(dest) {
            Some(Virtual::Integer(n)) => (n, false, Register::RESULT.name()),
            Some(Virtual::Capability(n)) if self.purecap => (n, true, Register::RESULT.name()),
            Some(_) => {
                report.bare(
                    system,
                    b"F004",
                    b"not emitted: an address in a capability register, but for purecap code",
                );
                return Ok(());
            }
            None => (0, self.purecap, dest),
        };
        if capability
            && n > 0
            && (n as usize) < CAP_REMAT_MAX
            && self.cap_remat_state[n as usize] == 1
        {
            return Ok(());
        }
        let place = line.child(0, 2);
        let kind = line.text(line.child(place, 0));
        let (addi, add) = if capability {
            (self.pointer_addi(), self.pointer_add())
        } else {
            (&b"addi"[..], &b"add"[..])
        };
        if kind == b"slot" {
            let at = match self.frame.find(line.text(line.child(place, 1))) {
                Some(o) => o,
                None => {
                    report.bare(
                        system,
                        b"F004",
                        b"not emitted: the address of a slot never declared",
                    );
                    return Ok(());
                }
            };
            let extra = match integer(line.text(line.child(place, 2))) {
                Some(v) => v,
                None => 0,
            };
            let offset = (self.layout.named + at) as i128 + extra;
            let base = self.frame_base();
            if fits12(offset) {
                self.immediate(system, out, addi, r, base, offset)?;
            } else {
                self.li(system, out, r, offset)?;
                self.instruction(system, out, &[add, r, base, r])?;
            }
        } else if self.cheriot && (kind == b"mmio" || kind == b"shared") {
            let name = line.text(line.child(place, 1));
            let given = line.text(line.child(place, 2));
            let permissions: &[u8] = if given.is_empty() { b"RW" } else { given };
            self.mmio_address(system, out, report, r, name, kind == b"shared", permissions)?;
        } else if self.cheriot && kind == b"sealed" {
            let name = line.text(line.child(place, 1));
            let size = line.text(line.child(place, 2));
            self.sealed_address(system, out, report, r, name, size)?;
        } else if self.cheriot && capability && kind == b"global" {
            self.compartment_address(system, out, r, line.text(line.child(place, 1)), true)?;
        } else if capability
            && kind == b"global"
            && !self.no_cap_table_relocs
            && !self.attrs.no_cap_relocs
        {
            self.got(system, out, r, line.text(line.child(place, 1)))?;
        } else {
            if !self.callback_address(system, out, report, r, line.text(line.child(place, 1)))? {
                if self.refuse_entry_address(system, report, kind, line.text(line.child(place, 1)))
                {
                    return Ok(());
                }
                self.la(system, out, r, line.text(line.child(place, 1)))?;
            }
        }
        let vreg_kill: &[u8] = r;
        self.sp_cache_kill_reg(vreg_kill);
        if n == 0 {
            return Ok(());
        }
        if capability {
            self.store_capability(system, out, Register::RESULT, n, Register::SPARE)
        } else {
            self.store_integer(system, out, Register::RESULT, n, Register::SPARE)
        }
    }

    fn call_statement(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
        line: &Line,
    ) -> Result<(), Error> {
        let name = line.text(line.child(0, 1));
        let args = line.child(0, 2);
        let mut pass = 0;
        let mut stack = 0u64;
        while pass < 2 {
            let mut c = Convention::new(self.arguments, self.xlen);
            let mut a = args + 1;
            while line.is_list(args) && !line.is_end(a) {
                let class = Class::parse(line.text(line.child(a, 0)));
                match class {
                    Some(Class::Float) => {
                        let k = c.float();
                        if pass == 1 {
                            self.float_argument(system, out, line, a, k)?;
                        }
                    }
                    Some(Class::Flat) => {
                        let mut f = line.child(a, 1);
                        while !line.is_end(f) {
                            if line.text(line.child(f, 0)) == b"float" {
                                let k = c.float();
                                if pass == 1 {
                                    self.float_argument(system, out, line, f, k)?;
                                }
                            } else if line.text(line.child(f, 0)) == b"cap" {
                                let place = c.capability(self.cap);
                                let value = line.text(line.child(f, 1));
                                self.give_capability(system, out, report, pass, place, value)?;
                            } else {
                                let place = c.argument();
                                let value = line.text(line.child(f, 1));
                                self.give_word(system, out, report, pass, place, value)?;
                            }
                            f = line.next(f);
                        }
                    }
                    Some(Class::Integer) => {
                        if self.purecap && line.text(line.child(a, 2)) == b"va" {
                            c.force_stack();
                        }
                        let place = c.argument();
                        self.give_word(
                            system,
                            out,
                            report,
                            pass,
                            place,
                            line.text(line.child(a, 1)),
                        )?;
                    }
                    Some(Class::Pair) => {
                        let t3 = line.text(line.child(a, 3));
                        let t4 = line.text(line.child(a, 4));
                        let t5 = line.text(line.child(a, 5));
                        if self.purecap && (t3 == b"va" || t4 == b"va" || t5 == b"va") {
                            c.force_stack();
                        }
                        let align = match integer(t3) {
                            Some(v) => v as u64,
                            None => self.xlen,
                        };
                        if t4 == b"even" {
                            c.even();
                        }
                        let (low, high) = c.pair(align);
                        self.give_word(
                            system,
                            out,
                            report,
                            pass,
                            low,
                            line.text(line.child(a, 1)),
                        )?;
                        self.give_word(
                            system,
                            out,
                            report,
                            pass,
                            high,
                            line.text(line.child(a, 2)),
                        )?;
                    }
                    Some(Class::Capability) if self.cap != 0 => {
                        if self.purecap && line.text(line.child(a, 2)) == b"va" {
                            c.force_stack();
                        }
                        let place = c.capability(self.cap);
                        self.give_capability(
                            system,
                            out,
                            report,
                            pass,
                            place,
                            line.text(line.child(a, 1)),
                        )?;
                    }
                    _ => {
                        if pass == 0 {
                            report.bare(
                                system,
                                b"F004",
                                b"not emitted: a call argument of this class",
                            );
                        }
                        c.argument();
                    }
                }
                a = line.next(a);
            }
            if pass == 0 {
                stack = c.stack;
            }
            pass += 1;
        }
        match virtual_register(name) {
            Some(Virtual::Integer(n)) => {
                self.load_integer(system, out, Register::T0, n)?;
                let jalr = self.flavoured(b"jalr");
                self.immediate(system, out, jalr, b"ra", b"t0", 0)?;
            }
            Some(Virtual::Capability(n))
                if self.cheriot && line.text(line.child(0, 4)) == b":callback" =>
            {
                self.callback_call(system, out, n, stack)?;
            }
            Some(Virtual::Capability(n)) if self.cap != 0 => {
                self.load_capability(system, out, Register::T0, n)?;
                let jalr = self.flavoured(b"jalr");
                self.immediate(system, out, jalr, b"ra", b"t0", 0)?;
            }
            _ => {
                if !self.compartment_call(system, out, report, name, stack)? {
                    if self.tail_call_next
                        && self.cheriot
                        && self.current_compartment().1 > 0
                        && self.layout.millicode_bytes == 0
                    {
                        self.epilogue_no_ret(system, out)?;
                        self.sp_cache_clear();
                        return self.instruction(system, out, &[b"cjal", b"zero", name]);
                    }
                    self.call(system, out, name)?;
                }
            }
        }
        self.sp_cache_clear();
        let result = line.child(0, 3);
        if line.is_list(result) && line.text(line.child(result, 0)) == b"float" {
            return self.float_result(system, out, line, result, 0);
        }
        if line.is_list(result) && line.text(line.child(result, 0)) == b"flat" {
            let (mut fk, mut ik) = (0, 0);
            let mut f = line.child(result, 1);
            while !line.is_end(f) {
                let fkind = line.text(line.child(f, 0));
                if fkind == b"float" {
                    self.float_result(system, out, line, f, fk)?;
                    fk += 1;
                } else {
                    let tok = line.text(line.child(f, 1));
                    let reg = Register::argument(Convention::result(ik));
                    match virtual_register(tok) {
                        Some(Virtual::Integer(n)) => {
                            self.store_integer(system, out, reg, n, Register::SPARE)?;
                        }
                        Some(Virtual::Capability(n)) => {
                            self.store_capability(system, out, reg, n, Register::SPARE)?;
                        }
                        Some(_) => {}
                        None => {
                            let src = reg.name();
                            if tok != src {
                                if self.cap != 0 && fkind == b"cap" {
                                    self.cap_move(system, out, tok, src)?;
                                } else {
                                    self.immediate(system, out, b"addi", tok, src, 0)?;
                                }
                            }
                        }
                    }
                    ik += 1;
                }
                f = line.next(f);
            }
            return Ok(());
        }
        if line.is_list(result) && line.children(result) > 0 {
            let words = line.children(result) - 1;
            let res_kind = line.text(line.child(result, 0));
            let mut k = 0;
            while k < words && k < 2 {
                let tok = line.text(line.child(result, k + 1));
                let reg = Register::argument(Convention::result(k));
                match virtual_register(tok) {
                    Some(Virtual::Integer(n)) => {
                        self.store_integer(system, out, reg, n, Register::SPARE)?;
                    }
                    Some(Virtual::Capability(n)) if self.cap != 0 => {
                        self.store_capability(system, out, reg, n, Register::SPARE)?;
                    }
                    Some(_) => {
                        report.bare(system, b"F004", b"not emitted: a call result of this class")
                    }
                    None => {
                        let src = reg.name();
                        if tok != src {
                            if self.cap != 0 && res_kind == b"cap" {
                                self.cap_move(system, out, tok, src)?;
                            } else {
                                self.immediate(system, out, b"addi", tok, src, 0)?;
                            }
                        }
                    }
                }
                k += 1;
            }
        }
        Ok(())
    }

    fn give_word(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
        pass: u32,
        place: Place,
        value: &[u8],
    ) -> Result<(), Error> {
        let n = match virtual_register(value) {
            Some(Virtual::Integer(n)) => n,
            Some(_) => {
                if pass == 0 {
                    report.bare(
                        system,
                        b"F004",
                        b"not emitted: a call argument that is not an integer register",
                    );
                }
                return Ok(());
            }
            None => {
                return match place {
                    Place::Stack(s) if pass == 0 => {
                        let store = self.store_word();
                        self.frame_access(system, out, store, value, b"sp", s, Register::SPARE)
                    }
                    Place::Register(k) if pass == 1 => {
                        let dst = Register::argument(k).name();
                        if value != dst {
                            self.immediate(system, out, b"addi", dst, value, 0)
                        } else {
                            Ok(())
                        }
                    }
                    _ => Ok(()),
                };
            }
        };
        match place {
            Place::Stack(s) if pass == 0 => {
                let r = Register::T2;
                self.load_integer(system, out, r, n)?;
                let store = self.store_word();
                self.frame_access(system, out, store, r.name(), b"sp", s, Register::SPARE)
            }
            Place::Register(k) if pass == 1 => {
                self.load_integer(system, out, Register::argument(k), n)
            }
            _ => Ok(()),
        }
    }

    fn float_argument(
        &mut self,
        system: &mut System,
        out: &mut Output,
        line: &Line,
        a: usize,
        k: usize,
    ) -> Result<(), Error> {
        let size = match integer(line.text(line.child(a, 1))) {
            Some(v) => v as u64,
            None => 8,
        };
        let (lo, hi) = Emit::float_words(line, a);
        self.float_in(system, out, float_register(k), size, lo, hi)
    }

    fn float_result(
        &mut self,
        system: &mut System,
        out: &mut Output,
        line: &Line,
        a: usize,
        k: usize,
    ) -> Result<(), Error> {
        let size = match integer(line.text(line.child(a, 1))) {
            Some(v) => v as u64,
            None => 8,
        };
        let (lo, hi) = Emit::float_words(line, a);
        self.float_out(system, out, float_register(k), size, lo, hi)
    }

    fn float_words(line: &Line, a: usize) -> (u32, u32) {
        let mut words = [0u32; 2];
        let mut k = 0;
        while k < 2 {
            if line.children(a) > k + 2
                && let Some(Virtual::Integer(n)) = virtual_register(line.text(line.child(a, k + 2)))
            {
                words[k] = n;
            }
            k += 1;
        }
        (words[0], words[1])
    }

    fn float_return(
        &mut self,
        system: &mut System,
        out: &mut Output,
        line: &Line,
        words: usize,
    ) -> Result<(), Error> {
        let mut fields = self.result_fields;
        if self.result_class == Class::Float {
            fields = Fields::new();
            fields.add(true, 0, self.result_size);
        }
        let mut word = 0;
        let (mut fk, mut ik) = (0, 0);
        let mut i = 0;
        while i < fields.count && word < words {
            let f = fields.field[i];
            let lo = self.word_register(line, word);
            if f.float {
                let hi = if f.size > self.xlen {
                    word += 1;
                    self.word_register(line, word)
                } else {
                    0
                };
                self.float_in(system, out, float_register(fk), f.size, lo, hi)?;
                fk += 1;
            } else if f.cap {
                let tok = line.text(line.child(0, word + 1));
                let dst = Register::argument(ik);
                match virtual_register(tok) {
                    Some(Virtual::Capability(n)) => {
                        self.load_capability(system, out, dst, n)?;
                    }
                    Some(_) => {
                        self.load_capability(system, out, dst, 0)?;
                    }
                    None => {
                        if tok != dst.name() {
                            self.cap_move(system, out, dst.name(), tok)?;
                        }
                    }
                }
                ik += 1;
            } else {
                let tok = line.text(line.child(0, word + 1));
                let dst = Register::argument(ik);
                match virtual_register(tok) {
                    Some(Virtual::Integer(n)) => {
                        self.load_integer(system, out, dst, n)?;
                    }
                    Some(_) => {
                        self.load_integer(system, out, dst, lo)?;
                    }
                    None => {
                        if tok != dst.name() {
                            self.immediate(system, out, b"addi", dst.name(), tok, 0)?;
                        }
                    }
                }
                ik += 1;
            }
            word += 1;
            i += 1;
        }
        Ok(())
    }

    fn word_register(&self, line: &Line, w: usize) -> u32 {
        match virtual_register(line.text(line.child(0, w + 1))) {
            Some(Virtual::Integer(n)) => n,
            _ => 0,
        }
    }

    fn give_capability(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
        pass: u32,
        place: Place,
        value: &[u8],
    ) -> Result<(), Error> {
        let n = match virtual_register(value) {
            Some(Virtual::Capability(n)) => n,
            Some(_) => {
                if pass == 0 {
                    report.bare(
                        system,
                        b"F004",
                        b"not emitted: a capability argument that is not a capability register",
                    );
                }
                return Ok(());
            }
            None => {
                return match place {
                    Place::Stack(s) if pass == 0 => {
                        let store = self.cap_store();
                        self.frame_access(system, out, store, value, b"sp", s, Register::SPARE)
                    }
                    Place::Register(k) if pass == 1 => {
                        let dst = Register::argument(k).name();
                        if value != dst {
                            self.cap_move(system, out, dst, value)
                        } else {
                            Ok(())
                        }
                    }
                    _ => Ok(()),
                };
            }
        };
        match place {
            Place::Stack(s) if pass == 0 => {
                let r = Register::T2;
                self.load_capability(system, out, r, n)?;
                let store = self.cap_store();
                self.frame_access(system, out, store, r.name(), b"sp", s, Register::SPARE)
            }
            Place::Register(k) if pass == 1 => {
                self.load_capability(system, out, Register::argument(k), n)
            }
            _ => Ok(()),
        }
    }

    fn return_statement(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
        line: &Line,
        is_last: bool,
    ) -> Result<(), Error> {
        let words = line.children(0) - 1;
        if self.result_class == Class::Float || self.result_class == Class::Flat {
            self.float_return(system, out, line, words)?;
            if is_last {
                return Ok(());
            }
            let mut ret = Key::new();
            ret.put(b".L")
                .put(&self.name[..self.name_length])
                .put(b".ret");
            let jal = self.flavoured(b"jal");
            return self.instruction(system, out, &[jal, b"zero", ret.get()]);
        }
        let mut k = 0;
        while k < words {
            if k >= 2 {
                report.bare(
                    system,
                    b"F004",
                    b"not emitted: a result of more than two words",
                );
                break;
            }
            let tok = line.text(line.child(0, k + 1));
            match virtual_register(tok) {
                Some(Virtual::Integer(n)) => {
                    self.load_integer(system, out, Register::argument(k), n)?
                }
                Some(Virtual::Capability(n)) if self.cap != 0 => {
                    self.load_capability(system, out, Register::argument(k), n)?
                }
                Some(_) => report.bare(system, b"F004", b"not emitted: a result of this class"),
                None => {
                    let dst = Register::argument(k).name();
                    if tok != dst {
                        if self.cap != 0 && self.result_class == Class::Capability {
                            self.cap_move(system, out, dst, tok)?;
                        } else {
                            self.immediate(system, out, b"addi", dst, tok, 0)?;
                        }
                    }
                }
            }
            k += 1;
        }
        if is_last {
            return Ok(());
        }
        let mut ret = Key::new();
        ret.put(b".L")
            .put(&self.name[..self.name_length])
            .put(b".ret");
        let jal = self.flavoured(b"jal");
        self.instruction(system, out, &[jal, b"zero", ret.get()])
    }

    fn machine(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
        line: &Line,
    ) -> Result<(), Error> {
        let h = line.head();
        if h == b"cmove" && line.children(0) == 3 {
            let dst = line.text(line.child(0, 1));
            if let Some(Virtual::Capability(v)) = virtual_register(dst)
                && v > 0
                && (v as usize) < CAP_REMAT_MAX
                && (self.cap_remat_state[v as usize] == 1 || self.cap_remat_state[v as usize] == 3)
            {
                return Ok(());
            }
        }
        if h == b"csetboundsimm" && line.children(0) == 4 {
            let dst = line.text(line.child(0, 1));
            if let Some(Virtual::Capability(v)) = virtual_register(dst)
                && v > 0
                && (v as usize) < CAP_REMAT_MAX
                && self.cap_remat_state[v as usize] == 1
                && self.cap_remat_bounds[v as usize] >= 0
            {
                return Ok(());
            }
        }
        let no_result = is_store(h) || is_branch(h) || h == b"jalr";
        let mut words: [Key; 8] = [
            Key::new(),
            Key::new(),
            Key::new(),
            Key::new(),
            Key::new(),
            Key::new(),
            Key::new(),
            Key::new(),
        ];
        let count = line.children(0) - 1;
        if count > 8 {
            report.bare(
                system,
                b"F004",
                b"not emitted: an instruction of more than eight operands",
            );
            return Ok(());
        }
        let mut result = 0u32;
        let mut result_capability = false;
        let mut k = 0;
        while k < count {
            let e = line.child(0, k + 1);
            if line.is_list(e) {
                self.operand_list(system, out, report, line, e, &mut words[k])?;
            } else {
                let t = line.text(e);
                match virtual_register(t) {
                    Some(Virtual::Integer(n)) => {
                        if k == 0 && !no_result {
                            result = n;
                            words[k].put(Register::RESULT.name());
                        } else {
                            let r = self.source(system, out, report, n)?;
                            words[k].put(r.name());
                        }
                    }
                    Some(Virtual::Vector(_)) => vector_name(t, &mut words[k]),
                    Some(Virtual::Capability(n)) if self.cap != 0 => {
                        if k == 0 && !no_result {
                            result = n;
                            result_capability = true;
                            words[k].put(Register::RESULT.name());
                        } else {
                            let r = self.source_capability(system, out, report, n)?;
                            words[k].put(r.name());
                        }
                    }
                    Some(Virtual::Capability(_)) => {
                        report.bare(
                            system,
                            b"F004",
                            b"not emitted: a capability register on a target without them",
                        );
                        return Ok(());
                    }
                    None => {
                        words[k].put(t);
                    }
                }
            }
            k += 1;
        }
        if self.far
            && count == 3
            && let Some(inverse) = inverse_branch(h)
        {
            self.labels += 1;
            let mut skip = Key::new();
            skip.put(b".L.far.").number(self.labels as u128, false);
            self.instruction(
                system,
                out,
                &[inverse, words[0].get(), words[1].get(), skip.get()],
            )?;
            let jal = self.flavoured(b"jal");
            self.instruction(system, out, &[jal, b"zero", words[2].get()])?;
            return self.instruction(system, out, &[b"label", skip.get()]);
        }
        let head = self.flavoured(h);
        if result_capability
            && result > 0
            && (result as usize) < CAP_REMAT_MAX
            && head == b"csetboundsimm"
            && self.cap_remat_state[result as usize] == 1
            && self.cap_remat_bounds[result as usize] >= 0
        {
            return Ok(());
        }
        if result == 0
            && head == b"addi"
            && count == 3
            && words[0].get() == words[1].get()
            && words[2].get() == b"0"
            && words[0].get() != b"zero"
            && words[0].get() != b"t0"
        {
            return Ok(());
        }
        if result == 0
            && (head == b"cmove" || head == b"ymv")
            && count == 2
            && words[0].get() == words[1].get()
        {
            return Ok(());
        }
        if result == 0 && count == 2 {
            let mem = words[1].get();
            if mem.len() > 9
                && mem.starts_with(b"(mem sp ")
                && mem[mem.len() - 1] == b')'
                && let Some(off) = integer(&mem[8..mem.len() - 1])
            {
                return self.memory(system, out, head, words[0].get(), b"sp", off);
            }
        }
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, head)?;
        let mut k = 0;
        while k < count {
            self.emitter.wrap(system, out, words[k].get())?;
            k += 1;
        }
        self.emitter.close(system, out)?;
        if is_store(head)
            || is_branch(head)
            || head == b"jal"
            || head == b"cjal"
            || head == b"jalr"
            || head == b"cjalr"
            || head.starts_with(b"amo")
            || head.starts_with(b"lr.")
            || head.starts_with(b"sc.")
        {
            self.sp_cache_clear();
        } else if count >= 1 {
            if words[0].get() == b"sp" {
                self.sp_cache_clear();
            } else {
                self.sp_cache_kill_reg(words[0].get());
            }
        }
        if result != 0 && result_capability {
            self.store_capability(system, out, Register::RESULT, result, Register::SPARE)?;
        } else if result != 0 {
            self.store_integer(system, out, Register::RESULT, result, Register::SPARE)?;
        }
        Ok(())
    }

    fn source(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
        n: u32,
    ) -> Result<Register, Error> {
        let r = match Register::source(self.sources) {
            Some(r) => r,
            None => {
                report.bare(
                    system,
                    b"F004",
                    b"not emitted: an instruction reading more than three registers",
                );
                Register::A4
            }
        };
        self.sources += 1;
        self.load_integer(system, out, r, n)?;
        Ok(r)
    }

    fn source_capability(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
        n: u32,
    ) -> Result<Register, Error> {
        let r = match Register::source(self.sources) {
            Some(r) => r,
            None => {
                report.bare(
                    system,
                    b"F004",
                    b"not emitted: an instruction reading more than three registers",
                );
                Register::A4
            }
        };
        self.sources += 1;
        self.load_capability(system, out, r, n)?;
        Ok(r)
    }

    fn operand_list(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
        line: &Line,
        e: usize,
        word: &mut Key,
    ) -> Result<(), Error> {
        let kind = line.text(line.child(e, 0));
        if kind == b"mem" {
            let base = line.text(line.child(e, 1));
            let offset = line.text(line.child(e, 2));
            let b = match virtual_register(base) {
                Some(Virtual::Integer(n)) => self.source(system, out, report, n)?.name(),
                Some(Virtual::Capability(n)) if self.cap != 0 => {
                    self.source_capability(system, out, report, n)?.name()
                }
                Some(_) => {
                    report.bare(
                        system,
                        b"F004",
                        b"not emitted: an access through a vector register, or a capability one without capabilities",
                    );
                    b"zero"
                }
                None => base,
            };
            word.put(b"(mem ").put(b).put(b" ").put(offset).put(b")");
            return Ok(());
        }
        if kind == b"slot" {
            let at = match self.frame.find(line.text(line.child(e, 1))) {
                Some(o) => o,
                None => {
                    report.bare(system, b"F004", b"not emitted: a slot never declared");
                    0
                }
            };
            let extra = match integer(line.text(line.child(e, 2))) {
                Some(v) => v,
                None => 0,
            };
            let offset = (self.layout.named + at) as i128 + extra;
            let base = self.frame_base();
            if fits12(offset) {
                word.put(b"(mem ")
                    .put(base)
                    .put(b" ")
                    .number(offset.unsigned_abs(), offset < 0)
                    .put(b")");
            } else {
                let far = Register::T2.name();
                self.li(system, out, far, offset)?;
                let add = self.pointer_add();
                self.instruction(system, out, &[add, far, base, far])?;
                word.put(b"(mem ").put(far).put(b" 0)");
            }
            return Ok(());
        }
        copy_list(line, e, word);
        Ok(())
    }

    fn global(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        report: &mut Report,
    ) -> Result<(), Error> {
        let root = nodes.get(system, 0)?;
        let name_index = nodes.get(system, root.first)?.next;
        let nn = nodes.get(system, name_index)?;
        let mut name = [0u8; NAME_BYTES];
        self.sp_cache_clear();
        let nl = nodes.text(system, &nn, &mut name)?;
        if nl > NAME_BYTES {
            report.error(
                system,
                nodes,
                b"F004",
                name_index,
                b"not emitted: a name longer than 260 bytes",
            );
            return Ok(());
        }
        let attrs = nn.next;
        let mut linkage = Linkage::read(system, nodes, attrs)?;
        if nl >= 4 && &name[..4] == b"_ZTV" {
            linkage.weak = true;
        }
        let size_index = nodes.get(system, attrs)?.next;
        let size_node = nodes.get(system, size_index)?;
        let align_node = nodes.get(system, size_node.next)?;
        let init = nodes.get(system, align_node.next)?;
        let size = size_node.value as u64;
        let mut align = align_node.value as u64;
        if linkage.align > align {
            align = linkage.align;
        }
        let is_sealed = linkage.sealed_key_length > 0;
        if is_sealed && align < 8 {
            align = 8;
        }
        let data = init.kind == Kind::Symbol && nodes.is(system, &init, b"bytes")?;
        let explicit_read_only = map_true(system, nodes, attrs, b":read-only")?;
        let zero_init =
            (init.kind == Kind::Symbol && !data) || (init.kind == Kind::Integer && init.value == 0);
        let zero = zero_init && !is_sealed && !explicit_read_only && linkage.section_length == 0;
        let read_only = !is_sealed && !zero && explicit_read_only;
        if is_sealed {
            self.section = NO_SECTION;
            self.emitter.open(system, out)?;
            self.emitter.atom(system, out, b".section")?;
            self.emitter.text(system, out, b".sealed_objects")?;
            self.emitter.open_map(system, out)?;
            self.emitter.atom(system, out, b":flags")?;
            self.emitter.text(system, out, b"aw")?;
            self.emitter.close(system, out)?;
            self.emitter.close(system, out)?;
        } else if linkage.section_length > 0 {
            let sec = &linkage.section[..linkage.section_length];
            let flags: &[u8] = if sec.starts_with(b".sealing_key")
                || sec.starts_with(b".compartment_sealing_keys")
                || sec.starts_with(b".rodata")
                || read_only
            {
                b"a"
            } else {
                b"aw"
            };
            self.section = NO_SECTION;
            self.emitter.open(system, out)?;
            self.emitter.atom(system, out, b".section")?;
            self.emitter.text(system, out, sec)?;
            self.emitter.open_map(system, out)?;
            self.emitter.atom(system, out, b":flags")?;
            self.emitter.text(system, out, flags)?;
            self.emitter.close(system, out)?;
            self.emitter.close(system, out)?;
        } else if self.data_sections {
            let (prefix, flags): (&[u8], &[u8]) = if zero {
                (b".bss.", b"aw")
            } else if read_only {
                (b".rodata.", b"a")
            } else {
                (b".data.", b"aw")
            };
            self.own_section(system, out, prefix, &name[..nl], flags, zero)?;
        } else {
            let section = if zero {
                BSS
            } else if read_only {
                RODATA
            } else {
                DATA
            };
            self.section(system, out, section)?;
        }
        let mut log = 0u32;
        while (1u64 << log) < align {
            log += 1;
        }
        let mut lk = Key::new();
        lk.number(log as u128, false);
        let name = &name[..nl];
        self.instruction(system, out, &[b".align", lk.get()])?;
        linkage.linkage(self, system, out, name)?;
        self.instruction(system, out, &[b".type", name, b"object"])?;
        self.label(system, out, name)?;
        if is_sealed {
            self.instruction(
                system,
                out,
                &[b".word", &linkage.sealed_key[..linkage.sealed_key_length]],
            )?;
            self.instruction(system, out, &[b".word", b"0"])?;
        }
        let total_size = if is_sealed { size + 8 } else { size };
        let mut sk = Key::new();
        sk.number(total_size as u128, false);
        if data {
            return self.instruction(system, out, &[b".size", name, sk.get()]);
        }
        if zero_init {
            let mut zk = Key::new();
            zk.number(size as u128, false);
            self.instruction(system, out, &[b".zero", zk.get()])?;
        } else {
            let v = if init.negative {
                (init.value as i128).wrapping_neg() as u128
            } else {
                init.value
            };
            let bytes = if size > 16 { 16 } else { size };
            self.emitter.open(system, out)?;
            self.emitter.atom(system, out, b".byte")?;
            let mut i = 0;
            while i < bytes {
                self.emitter
                    .number(system, out, ((v >> (8 * i)) & 0xff) as i128)?;
                i += 1;
            }
            self.emitter.close(system, out)?;
            if size > 16 {
                let mut rk = Key::new();
                rk.number((size - 16) as u128, false);
                self.instruction(system, out, &[b".zero", rk.get()])?;
            }
        }
        self.instruction(system, out, &[b".size", name, sk.get()])
    }

    fn data_bytes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
    ) -> Result<(), Error> {
        let root = nodes.get(system, 0)?;
        let head = nodes.get(system, root.first)?;
        let mut at = head.next;
        if nodes.is(system, &head, b"capability")? || nodes.is(system, &head, b"address")? {
            let is_cap = nodes.is(system, &head, b"capability")?;
            let s = nodes.get(system, at)?;
            let mut expr = [0u8; NAME_BYTES + 48];
            let el = if s.kind == Kind::List && s.first != NO_NODE {
                let op = nodes.get(system, s.first)?;
                let sym = nodes.get(system, op.next)?;
                let off = nodes.get(system, sym.next)?;
                let mut sw = [0u8; NAME_BYTES];
                let sl = nodes.text(system, &sym, &mut sw)?.min(NAME_BYTES);
                let mut ok = Key::new();
                ok.number(off.value, off.negative);
                let pieces: [&[u8]; 5] = [b"(+ ", &sw[..sl], b" ", ok.get(), b")"];
                let mut l = 0;
                let mut i = 0;
                while i < pieces.len() {
                    let p = pieces[i];
                    expr[l..l + p.len()].copy_from_slice(p);
                    l += p.len();
                    i += 1;
                }
                l
            } else {
                nodes.text(system, &s, &mut expr)?.min(NAME_BYTES)
            };
            let d: &[u8] = if is_cap {
                let mut d = CHERICAP;
                if s.next != NO_NODE {
                    let m = nodes.get(system, s.next)?;
                    if nodes.is(system, &m, b"read-only")? {
                        d = CHERICAP_READ_ONLY;
                    }
                }
                d
            } else if self.xlen == 8 {
                b".dword"
            } else {
                b".word"
            };
            return self.instruction(system, out, &[d, &expr[..el]]);
        }
        let v = nodes.get(system, at)?;
        if !shape::is_vector(&v) {
            return Err(Error::BadToken);
        }
        at = v.first;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b".byte")?;
        while at != NO_NODE {
            let b = nodes.get(system, at)?;
            self.emitter.number(system, out, (b.value & 0xff) as i128)?;
            at = b.next;
        }
        self.emitter.close(system, out)
    }

    pub(crate) fn loc_line(
        &mut self,
        system: &mut System,
        out: &mut Output,
        line: &Line,
    ) -> Result<(), Error> {
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b".loc")?;
        let mut e = line.child(0, 1);
        while !line.is_end(e) {
            if line.is_text(e) {
                self.emitter.text(system, out, line.text(e))?;
            } else {
                self.emitter.atom(system, out, line.text(e))?;
            }
            e = line.next(e);
        }
        self.emitter.close(system, out)
    }
}

fn vector_name(text: &[u8], out: &mut Key) {
    match virtual_register(text) {
        Some(Virtual::Vector(n)) => {
            let r = if n == 0 { 0 } else { (n - 1) % 31 + 1 };
            out.put(b"v").number(r as u128, false);
        }
        _ => {
            out.put(text);
        }
    }
}

fn copy_list(line: &Line, e: usize, out: &mut Key) {
    let (open, close) = line.brackets(e);
    out.put(&[open]);
    let mut c = e + 1;
    let mut first = true;
    while !line.is_end(c) {
        if !first {
            out.put(b" ");
        }
        first = false;
        if line.is_list(c) {
            copy_list(line, c, out);
        } else if line.is_text(c) {
            out.put(b"\"").put(line.text(c)).put(b"\"");
        } else {
            out.put(line.text(c));
        }
        c = line.next(c);
    }
    out.put(&[close]);
}

fn stage_is(system: &mut System, nodes: &mut Nodes, stage: &[u8]) -> Result<bool, Error> {
    module_has(system, nodes, b":stage", stage)
}

fn module_has(
    system: &mut System,
    nodes: &mut Nodes,
    key: &[u8],
    value: &[u8],
) -> Result<bool, Error> {
    let root = nodes.get(system, 0)?;
    let name = nodes.get(system, root.first)?.next;
    if name == NO_NODE {
        return Ok(false);
    }
    let attrs = nodes.get(system, name)?.next;
    if attrs == NO_NODE {
        return Ok(false);
    }
    let a = nodes.get(system, attrs)?;
    if !crate::shape::shape::is_map(&a) {
        return Ok(false);
    }
    let mut at = a.first;
    while at != NO_NODE {
        let k = nodes.get(system, at)?;
        if k.next == NO_NODE {
            break;
        }
        let v = nodes.get(system, k.next)?;
        if nodes.is(system, &k, key)? && nodes.is(system, &v, value)? {
            return Ok(true);
        }
        at = v.next;
    }
    Ok(false)
}

fn map_true(system: &mut System, nodes: &mut Nodes, attrs: u32, key: &[u8]) -> Result<bool, Error> {
    if attrs == NO_NODE {
        return Ok(false);
    }
    let m = nodes.get(system, attrs)?;
    if !shape::is_map(&m) {
        return Ok(false);
    }
    let mut at = m.first;
    while at != NO_NODE {
        let k = nodes.get(system, at)?;
        if k.next == NO_NODE {
            break;
        }
        let v = nodes.get(system, k.next)?;
        if nodes.is(system, &k, key)? && nodes.is(system, &v, b"true")? {
            return Ok(true);
        }
        at = v.next;
    }
    Ok(false)
}

const CHERICAP: &[u8] = b".capability";

const CHERICAP_READ_ONLY: &[u8] = b".capability-ro";

const SECTION_OWN: u8 = 0xfe;

impl Emit {
    fn own_section(
        &mut self,
        system: &mut System,
        out: &mut Output,
        prefix: &[u8],
        name: &[u8],
        flags: &[u8],
        nobits: bool,
    ) -> Result<(), Error> {
        self.section = SECTION_OWN;
        let mut full = Key::new();
        full.put(prefix).put(name);
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b".section")?;
        self.emitter.text(system, out, full.get())?;
        self.emitter.open_map(system, out)?;
        self.emitter.atom(system, out, b":flags")?;
        self.emitter.text(system, out, flags)?;
        if nobits {
            self.emitter.atom(system, out, b":type")?;
            self.emitter.text(system, out, b"nobits")?;
        }
        self.emitter.close(system, out)?;
        self.emitter.close(system, out)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Linkage {
    internal: bool,
    weak: bool,
    is_const: bool,
    naked: bool,
    no_instrument: bool,
    no_sanitize: bool,
    no_sanitize_cov: bool,
    no_patchable: bool,
    no_cap_relocs: bool,
    variadic: bool,
    align: u64,
    section: [u8; NAME_BYTES],
    section_length: usize,
    pub(crate) compartment: [u8; COMPARTMENT_NAME],
    pub(crate) compartment_length: usize,
    pub(crate) entry: bool,
    pub(crate) libcall: bool,
    pub(crate) callback: bool,
    pub(crate) interrupts: u8,
    pub(crate) min_stack: u64,
    pub(crate) mangled: [u8; NAME_BYTES],
    pub(crate) mangled_length: usize,
    pub(crate) sealed_key: [u8; NAME_BYTES],
    pub(crate) sealed_key_length: usize,
}

pub(crate) const COMPARTMENT_NAME: usize = 64;

impl Linkage {
    pub(crate) fn new() -> Linkage {
        Linkage {
            internal: false,
            weak: false,
            is_const: false,
            naked: false,
            no_instrument: false,
            no_sanitize: false,
            no_sanitize_cov: false,
            no_patchable: false,
            no_cap_relocs: false,
            variadic: false,
            align: 0,
            section: [0; NAME_BYTES],
            section_length: 0,
            compartment: [0; COMPARTMENT_NAME],
            compartment_length: 0,
            mangled: [0; NAME_BYTES],
            mangled_length: 0,
            sealed_key: [0; NAME_BYTES],
            sealed_key_length: 0,
            entry: false,
            libcall: false,
            callback: false,
            interrupts: 0,
            min_stack: 0,
        }
    }

    pub(crate) fn read(
        system: &mut System,
        nodes: &mut Nodes,
        list: u32,
    ) -> Result<Linkage, Error> {
        let mut l = Linkage::new();
        if list == NO_NODE {
            return Ok(l);
        }
        let node = nodes.get(system, list)?;
        if !crate::shape::shape::is_map(&node) {
            return Ok(l);
        }
        let mut at = node.first;
        while at != NO_NODE {
            let key = nodes.get(system, at)?;
            if key.next == NO_NODE {
                break;
            }
            let mut k = [0u8; NAME_BYTES];
            let kl = nodes.text(system, &key, &mut k)?.min(NAME_BYTES);
            let v = nodes.get(system, key.next)?;
            at = v.next;
            let value = Some(v);
            let on = match value {
                None => true,
                Some(v) => {
                    let mut t = [0u8; NAME_BYTES];
                    let tl = nodes.text(system, &v, &mut t)?.min(NAME_BYTES);
                    &t[..tl] != b"false"
                }
            };
            match &k[..kl] {
                b":private" => l.internal = on,
                b":weak" => l.weak = on,
                b":cpp/inline" | b":cpp/in-class" | b":cpp/template" | b":cpp/made"
                | b":cpp/constexpr" => {
                    if on {
                        l.weak = true;
                    }
                }
                b":const" => l.is_const = on,
                b":naked" => l.naked = on,
                b":no-instrument" => l.no_instrument = on,
                b":no-sanitize" => l.no_sanitize = on,
                b":no-sanitize-cov" => l.no_sanitize_cov = on,
                b":no-patchable" => l.no_patchable = on,
                b":no-cap-relocs" => l.no_cap_relocs = on,
                b":variadic" => l.variadic = on,
                b":align" => {
                    if let Some(v) = value
                        && v.kind == Kind::Integer
                    {
                        l.align = v.value as u64;
                    }
                }
                b":section" => {
                    if let Some(v) = value {
                        l.section_length = nodes.text(system, &v, &mut l.section)?.min(NAME_BYTES);
                    }
                }
                b":compartment" => {
                    if let Some(v) = value {
                        let mut t = [0u8; NAME_BYTES];
                        let n = nodes.text(system, &v, &mut t)?.min(COMPARTMENT_NAME);
                        l.compartment[..n].copy_from_slice(&t[..n]);
                        l.compartment_length = n;
                    }
                }
                b":entry" => l.entry = on,
                b":libcall" => l.libcall = on,
                b":cpp/mangled" => {
                    if let Some(v) = value {
                        l.mangled_length = nodes.text(system, &v, &mut l.mangled)?.min(NAME_BYTES);
                    }
                }
                b":sealed-key" => {
                    if let Some(v) = value {
                        l.sealed_key_length =
                            nodes.text(system, &v, &mut l.sealed_key)?.min(NAME_BYTES);
                    }
                }
                b":callback" => l.callback = on,
                b":interrupts" => {
                    if let Some(v) = value {
                        if nodes.is(system, &v, b":enabled")? {
                            l.interrupts = 1;
                        } else if nodes.is(system, &v, b":disabled")? {
                            l.interrupts = 2;
                        }
                    }
                }
                b":min-stack" => {
                    if let Some(v) = value
                        && v.kind == Kind::Integer
                    {
                        l.min_stack = v.value as u64;
                    }
                }
                _ => {}
            }
        }
        Ok(l)
    }

    fn align_log(&self, least: u32) -> u32 {
        let mut log = 0u32;
        while log < 12 && (1u64 << log) < self.align {
            log += 1;
        }
        if log > least { log } else { least }
    }

    fn linkage(
        &self,
        e: &mut Emit,
        system: &mut System,
        out: &mut Output,
        name: &[u8],
    ) -> Result<(), Error> {
        if self.internal {
            Ok(())
        } else if self.weak {
            e.instruction(system, out, &[b".weak", name])
        } else {
            e.instruction(system, out, &[b".globl", name])
        }
    }
}

fn contains_bytes(hay: &[u8], needle: &[u8]) -> bool {
    if needle.len() > hay.len() {
        return false;
    }
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if &hay[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}
