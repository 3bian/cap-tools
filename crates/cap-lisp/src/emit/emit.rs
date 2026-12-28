// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::emitter::Emitter;
use cap_common::lisp::error::Error;
use cap_common::lisp::filter::Filter;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_common::text::names::Names;
use cap_common::window::output::Output;
use cap_common::window::store::Store;

use super::float::Choice;
use super::rules::{Record, Rule, Rules};
use super::scope::{SLOT_NAME, Scope};
use crate::analyze::analyze::Check;
use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::shape::word::Word;
use crate::types::info::{Info, Shape, Ty, UNKNOWN};
use crate::types::key::Key;
use crate::types::types::{NEVER, Parsed, UNIT, text};

#[path = "atomic.rs"]
pub(crate) mod atomic;
#[path = "atomic_library.rs"]
pub(crate) mod atomic_library;

#[path = "bounds_elision.rs"]
pub(crate) mod bounds_elision;
#[path = "data.rs"]
mod data;
#[path = "drops.rs"]
mod drops;
#[path = "include.rs"]
mod include;
#[path = "slices.rs"]
mod slices;
#[path = "variants.rs"]
mod variants;
#[path = "written.rs"]
mod written;

#[path = "constructor.rs"]
mod constructor;
#[path = "control.rs"]
mod control;
#[path = "expression.rs"]
mod expression;
#[path = "extended.rs"]
mod extended;
#[path = "function.rs"]
mod function;
#[path = "inline.rs"]
mod inline;
#[path = "memory.rs"]
mod memory;
#[path = "quad.rs"]
mod quad;
#[path = "selection.rs"]
mod selection;

const BINDINGS: usize = 8;
const INLINES: usize = 4096;
const INLINE_DEPTH: u32 = 16;

#[derive(Clone, Copy)]
struct InlineReturn {
    end: u32,
    dest: Value,
    dest_slot: Option<u32>,
    ty: Ty,
    mark: usize,
}
const NUMBERED: usize = 10;
const TAGS: usize = 512;
const LOOPS: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Value {
    Reg(u32),
    Pair(u32, u32),
    Addr(u32),
    Unit,
    Never,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Binding {
    name: Word,
    node: u32,
    immediate: bool,
    value: i128,
    pub(crate) reg: u32,
    pub(crate) reg_hi: u32,
    text: [u8; 128],
    text_length: usize,
}

impl Binding {
    pub(crate) fn new() -> Binding {
        Binding {
            name: Word::empty(),
            node: NO_NODE,
            immediate: false,
            value: 0,
            reg: 0,
            reg_hi: 0,
            text: [0; 128],
            text_length: 0,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Place {
    base: u32,
    offset: u64,
    ty: Ty,
    bit: u32,
    width: u32,
    descriptor: u32,
}

pub(crate) const NO_DESCRIPTOR: u32 = u32::MAX;

impl Place {
    pub(crate) fn new(base: u32, offset: u64, ty: Ty) -> Place {
        Place {
            base,
            offset,
            ty,
            bit: 0,
            width: 0,
            descriptor: NO_DESCRIPTOR,
        }
    }

    pub(crate) fn with_descriptor(base: u32, offset: u64, ty: Ty, descriptor: u32) -> Place {
        Place {
            base,
            offset,
            ty,
            bit: 0,
            width: 0,
            descriptor,
        }
    }
}

struct Expansion {
    rule: Rule,
    bindings: [Binding; BINDINGS],
    count: usize,
    dest: u32,
    dest_hi: u32,
    temps: [u32; NUMBERED],
    temps_hi: [u32; NUMBERED],
    labels: [u32; NUMBERED],
    operand: Ty,
    result: Ty,
    amount: u32,
    amount_trap: bool,
    addresses: bool,
    authority: u32,
    soft: bool,
}

pub struct Lower {
    pub check: Check,
    pub rules: Rules,
    emitter: Emitter,
    scope: Scope,
    module_seen: bool,
    pub(crate) c_or_cpp: bool,
    pub(crate) is_cpp: bool,
    name: [u8; NAME_BYTES],
    name_length: usize,
    vregs: u32,
    cap_vregs: u32,
    pub(crate) vec_vregs: u32,
    labels: u32,
    pub(crate) traps: u32,
    result: Ty,
    loops: [(u32, u32); LOOPS],
    loop_marks: [(usize, usize); LOOPS],
    loop_count: usize,
    tags: [(u32, u32); TAGS],
    tag_marks: [usize; TAGS],
    tag_count: usize,
    pub(crate) xlen: u64,
    pub(crate) place_unbounded: bool,
    pub(crate) place_addressed: bool,
    slots_full: bool,
    result_slot: [u8; NAME_BYTES],
    result_slot_length: usize,
    result_choice: Choice,
    inlines: Option<Nodes>,
    inline_names: [(u32, u32, u8); INLINES],
    inline_count: usize,
    out_of_line: [u32; 4096],
    out_of_line_full: bool,
    inline_depth: u32,
    current_always_inline: bool,
    inline_stack: [u32; 32],
    depth: u32,
    too_deep: bool,
    inline_return: Option<InlineReturn>,
    pub(super) sret_slot: Option<(u32, Ty)>,
    pub(super) sret_used: bool,
    inline_failed: (u8, u32),
    destructors_checked: ([Ty; drops::CHECKED], usize),
    destructor_fault: (u8, Ty),
    consts: Names,
    const_values: Store,
    pub(super) const_exprs: [(u32, u32); CONST_EXPRS],
    pub(super) const_expr_count: usize,
    slot_sizes: Store,
    directory: [u8; 1024],
    directory_length: usize,
    renamed: [(u32, u32); RENAMED],
    renamed_count: usize,
    pub(super) parts: [(u32, [u8; NAME_BYTES], usize, Ty); data::PARTS],
    pub(super) part_count: usize,
    pub(super) read_only_part: bool,
    pub(super) top_name: [u8; NAME_BYTES],
    pub(super) top_name_length: usize,
    pub(super) part_symbols: u32,
    pub(super) literals: [u32; LITERALS],
    pub(super) literal_count: usize,
    pub(super) module_name: [u8; NAME_BYTES],
    pub(super) module_name_length: usize,
    pub(super) unit_compartment: [u8; NAME_BYTES],
    pub(super) unit_compartment_length: usize,
    pub(super) const_bools: [([u8; 32], usize, i8); 32],
    pub(super) const_bool_count: usize,
    pub(crate) written: written::Written,
    pub(crate) bounds_elision: bounds_elision::BoundsElision,
    pub(super) valid_tag_cache: [(u32, u32); 16],
    pub(super) valid_tag_count: usize,
    pub(super) valid_tag_escaped: [u64; 32],
}

const RENAMED: usize = 256;
pub(super) const CONST_EXPRS: usize = 128;
pub(super) const LITERALS: usize = 1024;

const CONST: usize = 20;

fn nodes_name(system: &mut System, nodes: &mut Nodes) -> Result<([u8; NAME_BYTES], usize), Error> {
    let root = nodes.get(system, 0)?;
    let at = nodes.get(system, root.first)?.next;
    let n = nodes.get(system, at)?;
    let mut t = [0u8; NAME_BYTES];
    let l = text(system, nodes, &n, &mut t)?;
    Ok((t, l))
}

fn v_next(system: &mut System, nodes: &mut Nodes, at: u32) -> Result<u32, Error> {
    crate::shape::shape::next_pair(system, nodes, at)
}

fn signed(x: i128, bits: u32) -> i128 {
    if x & (1i128 << (bits - 1)) != 0 {
        x - (1i128 << bits)
    } else {
        x
    }
}

fn value_text(v: Value, out: &mut Key) -> bool {
    match v {
        Value::Reg(r) => {
            out.put(b" ");
            rd(r, out);
            true
        }
        Value::Pair(lo, hi) => {
            out.put(b" ");
            rd(lo, out);
            out.put(b" ");
            rd(hi, out);
            true
        }
        _ => false,
    }
}

fn arg_text(v: Value, out: &mut Key) {
    match v {
        Value::Pair(..) => {
            out.put(b"(pair");
        }
        Value::Reg(r) if r >= CAP_BASE => {
            out.put(b"(cap");
        }
        _ => {
            out.put(b"(int");
        }
    }
    value_text(v, out);
    out.put(b")");
}

pub const VEC_BASE: u32 = 1 << 29;
pub const CAP_BASE: u32 = 1 << 30;

const SLOT_SIZE: usize = 1 + SLOT_NAME + 8;

pub(crate) fn rd(n: u32, out: &mut Key) {
    if (VEC_BASE..CAP_BASE).contains(&n) {
        out.put(b"%v").number((n - VEC_BASE) as u128, false);
    } else if n >= CAP_BASE {
        out.put(b"%c").number((n - CAP_BASE) as u128, false);
    } else {
        out.put(b"%").number(n as u128, false);
    }
}

impl Lower {
    pub fn new(system: &mut System, directory: &[u8], target: Target) -> Result<Lower, Error> {
        let mut rules = Rules::new(system, directory)?;
        if let Some(bad) = rules.read(system, directory, &target)? {
            let _ = bad;
            return Err(Error::BadToken);
        }
        let check = Check::new(system, directory, target)?;
        let xlen = check.types.xlen;
        let mut d = [0u8; 1024];
        let dl = if directory.len() > 1024 {
            1024
        } else {
            directory.len()
        };
        d[..dl].copy_from_slice(&directory[..dl]);
        Ok(Lower {
            consts: Names::new(system, directory, 2).map_err(Error::Window)?,
            const_values: Store::new(system, directory, CONST, 2).map_err(Error::Window)?,
            const_exprs: [(0, NO_NODE); CONST_EXPRS],
            const_expr_count: 0,
            slot_sizes: Store::new(system, directory, SLOT_SIZE, 2).map_err(Error::Window)?,
            directory: d,
            directory_length: dl,
            renamed: [(0, 0); RENAMED],
            renamed_count: 0,
            parts: [(NO_NODE, [0; NAME_BYTES], 0, UNKNOWN); data::PARTS],
            part_count: 0,
            read_only_part: false,
            top_name: [0; NAME_BYTES],
            top_name_length: 0,
            part_symbols: 0,
            literals: [NO_NODE; LITERALS],
            literal_count: 0,
            module_name: [0; NAME_BYTES],
            module_name_length: 0,
            unit_compartment: [0; NAME_BYTES],
            unit_compartment_length: 0,
            const_bools: [([0; 32], 0, -1); 32],
            const_bool_count: 0,
            written: written::Written::new(),
            bounds_elision: bounds_elision::BoundsElision::new(),
            valid_tag_cache: [(u32::MAX, 0); 16],
            valid_tag_count: 0,
            valid_tag_escaped: [0; 32],
            check,
            rules,
            emitter: Emitter::new(),
            scope: Scope::new(),
            module_seen: false,
            c_or_cpp: false,
            is_cpp: false,
            name: [0; NAME_BYTES],
            name_length: 0,
            vregs: 0,
            cap_vregs: 0,
            vec_vregs: 0,
            labels: 0,
            traps: 0,
            result: UNIT,
            loops: [(0, 0); LOOPS],
            loop_marks: [(0, 0); LOOPS],
            loop_count: 0,
            tags: [(0, 0); TAGS],
            tag_marks: [0; TAGS],
            tag_count: 0,
            xlen,
            place_unbounded: false,
            place_addressed: false,
            slots_full: false,
            result_slot: [0; NAME_BYTES],
            result_slot_length: 0,
            result_choice: Choice::Normal,
            inlines: Some(Nodes::new(system, directory, 2)?),
            inline_names: [(0, 0, 0); INLINES],
            inline_count: 0,
            out_of_line: [0; 4096],
            out_of_line_full: false,
            inline_depth: 0,
            current_always_inline: false,
            inline_stack: [NO_NODE; 32],
            depth: 0,
            too_deep: false,
            inline_return: None,
            sret_slot: None,
            sret_used: false,
            inline_failed: (0, 0),
            destructors_checked: ([0; drops::CHECKED], 0),
            destructor_fault: (0, 0),
        })
    }

    pub fn finish(&mut self, system: &mut System) {
        self.rules.finish(system);
        self.consts.finish(system);
        self.const_values.finish(system);
        self.slot_sizes.finish(system);
        self.check.declarations.finish(system);
        self.check.macros.finish(system);
        self.check.types.finish(system);
        if let Some(n) = self.inlines.as_mut() {
            n.finish(system);
        }
    }

    pub fn scan_writes(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        let root = nodes.get(system, 0)?;
        if root.kind == Kind::List && root.first != NO_NODE {
            let h = nodes.get(system, root.first)?;
            if h.kind == Kind::Symbol && nodes.is(system, &h, b"ns")? {
                let name_at = h.next;
                if name_at != NO_NODE {
                    let attrs = nodes.get(system, name_at)?.next;
                    if attrs != NO_NODE {
                        let mut lang = [0u8; NAME_BYTES];
                        if let Some(n) = crate::shape::shape::attr_text(
                            system,
                            nodes,
                            attrs,
                            b":language",
                            &mut lang,
                        )? {
                            let v = &lang[..n];
                            self.c_or_cpp =
                                v == b"c" || v == b"c++" || v == b":c" || v == b":c++";
                            self.is_cpp = v == b"c++" || v == b":c++";
                        }
                    }
                }
            } else if self.unit_compartment_length == 0
                && h.kind == Kind::Symbol
                && nodes.is(system, &h, b"defn")?
            {
                let name_at = h.next;
                if name_at != NO_NODE {
                    let attrs = nodes.get(system, name_at)?.next;
                    if attrs != NO_NODE {
                        let mut comp = [0u8; NAME_BYTES];
                        if let Some(n) = crate::shape::shape::attr_text(
                            system,
                            nodes,
                            attrs,
                            b":compartment",
                            &mut comp,
                        )? {
                            self.unit_compartment[..n].copy_from_slice(&comp[..n]);
                            self.unit_compartment_length = n;
                        }
                    }
                }
            }
        }
        self.written.form(system, nodes)?;
        self.scan_pre_inline(system, nodes)
    }

    pub fn writes_unknown(&mut self) {
        self.written.give_up();
    }

    pub fn form(
        &mut self,
        system: &mut System,
        filter: &mut Filter,
        report: &mut Report,
    ) -> Result<bool, Error> {
        self.too_deep = false;
        let root = filter.nodes.get(system, 0)?;
        let mut head = [0u8; NAME_BYTES];
        let mut hl = 0;
        if root.kind == Kind::List && root.first != NO_NODE {
            let h = filter.nodes.get(system, root.first)?;
            if h.kind == Kind::Symbol {
                hl = text(system, &mut filter.nodes, &h, &mut head)?;
            }
        }
        let h = &head[..hl];
        if !self.module_seen {
            self.module_seen = true;
            if h != b"ns" || !self.stage_is(system, &mut filter.nodes, b"checked")? {
                report.error(
                    system,
                    &mut filter.nodes,
                    b"E008",
                    0,
                    b"`cap-lisp lower` reads checked LISP, the output of `cap-lisp check`",
                );
                return Ok(false);
            }
            self.module(system, filter)?;
            return Ok(true);
        }
        match h {
            b"defn" => {
                let mut kept = crate::analyze::analyze::Kept::new();
                self.check
                    .top(system, &mut filter.nodes, 0, report, &mut kept)?;
                let always = self.inline_always(system, &mut filter.nodes)?;
                let auto = if always {
                    0
                } else {
                    self.classify_auto_inline(system, &mut filter.nodes)?
                };
                let can_skip = self.inline_count < INLINES
                    && !self.was_called_out_of_line(system, &mut filter.nodes)?
                    && always
                    && self.is_private_defn(system, &mut filter.nodes)?;
                if !can_skip {
                    self.function(system, &mut filter.nodes, &mut filter.output, report)?;
                }
                if always {
                    self.keep_inline(system, &mut filter.nodes, 1)?;
                } else if auto != 0 {
                    let flags = if auto == 2 || auto == 4 || auto == 8 {
                        auto
                    } else {
                        0
                    };
                    self.keep_inline(system, &mut filter.nodes, flags)?;
                }
            }
            b"declare" | b"extern" | b"import" | b"mmio-import" | b"asm-global" | b"asm-text"
            | b"loc" | b"declare-record" => {
                if h == b"declare" && self.inline_always(system, &mut filter.nodes)? {
                    self.note_inline(system, &mut filter.nodes, NO_NODE, 1)?;
                }
                if h == b"extern" || h == b"declare" {
                    let nodes = &mut filter.nodes;
                    let root = nodes.get(system, 0)?;
                    let name_at = nodes.get(system, root.first)?.next;
                    if name_at != NO_NODE {
                        let nn = nodes.get(system, name_at)?;
                        let mut nb = [0u8; NAME_BYTES];
                        let nl = text(system, nodes, &nn, &mut nb)?;
                        if h == b"extern"
                            || crate::analyze::inputs::has_unmangled_attr(system, nodes, nn.next)?
                        {
                            let _ = self.check.link_set(system, &nb[..nl], &nb[..nl])?;
                        } else {
                            let mut existing = [0u8; NAME_BYTES];
                            if self
                                .check
                                .link_find(system, &nb[..nl], &mut existing)?
                                .is_none()
                            {
                                let mut qb = [0u8; NAME_BYTES];
                                if let Some(ql) = crate::analyze::inputs::qualify_symbol(
                                    &self.module_name[..self.module_name_length],
                                    &nb[..nl],
                                    &mut qb,
                                ) {
                                    let _ = self.check.link_set(system, &nb[..nl], &qb[..ql])?;
                                }
                            }
                        }
                    }
                }
                if !(h == b"import" && self.import(system, &mut filter.nodes, report)?) {
                    let mut kept = crate::analyze::analyze::Kept::new();
                    self.check
                        .top(system, &mut filter.nodes, 0, report, &mut kept)?;
                }
                if h == b"asm-global" || h == b"asm-text" {
                    self.asm_form(
                        system,
                        &mut filter.nodes,
                        &mut filter.output,
                        &mut filter.printer,
                        h,
                    )?;
                } else {
                    filter
                        .printer
                        .datum(system, &mut filter.nodes, 0, &mut filter.output)?;
                    filter.output.write(system, b"\n").map_err(Error::Window)?;
                }
            }
            b"defalias" => {
                let mut kept = crate::analyze::analyze::Kept::new();
                self.check
                    .top(system, &mut filter.nodes, 0, report, &mut kept)?;
                let nodes = &mut filter.nodes;
                let out = &mut filter.output;
                let root = nodes.get(system, 0)?;
                let h_at = nodes.get(system, root.first)?.next;
                let hn = nodes.get(system, h_at)?;
                let attrs_at = hn.next;
                let gn_at = if attrs_at != NO_NODE
                    && crate::shape::shape::is_map(&nodes.get(system, attrs_at)?)
                {
                    nodes.get(system, attrs_at)?.next
                } else {
                    attrs_at
                };
                let gn = nodes.get(system, gn_at)?;
                let mut a = [0u8; NAME_BYTES];
                let al = text(system, nodes, &hn, &mut a)?;
                let mut g = [0u8; NAME_BYTES];
                let gl = text(system, nodes, &gn, &mut g)?;
                self.emitter.open(system, out)?;
                self.emitter.atom(system, out, b"defalias")?;
                self.emitter.atom(system, out, linker(&a[..al]))?;
                if attrs_at != gn_at && nodes.get(system, attrs_at)?.first != NO_NODE {
                    self.attrs(system, nodes, out, attrs_at)?;
                }
                self.emitter.atom(system, out, linker(&g[..gl]))?;
                self.emitter.close(system, out)?;
            }
            b"def" => {
                let mut kept = crate::analyze::analyze::Kept::new();
                self.check
                    .top(system, &mut filter.nodes, 0, report, &mut kept)?;
                if crate::shape::shape::is_const_def(system, &mut filter.nodes, 0)? {
                    self.constant(system, &mut filter.nodes, Some(&mut filter.output), report)?;
                } else {
                    self.global(system, &mut filter.nodes, &mut filter.output, report)?;
                }
            }
            _ => {
                let mut kept = crate::analyze::analyze::Kept::new();
                self.check
                    .top(system, &mut filter.nodes, 0, report, &mut kept)?;
            }
        }
        Ok(true)
    }

    fn stage_is(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        stage: &[u8],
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
        let mut t = [0u8; NAME_BYTES];
        match crate::shape::shape::attr_text(system, nodes, attrs, b":stage", &mut t)? {
            Some(n) => Ok(&t[..n] == stage),
            None => Ok(false),
        }
    }

    fn module(&mut self, system: &mut System, filter: &mut Filter) -> Result<(), Error> {
        let nodes = &mut filter.nodes;
        let out = &mut filter.output;
        let root = nodes.get(system, 0)?;
        let name = nodes.get(system, root.first)?.next;
        let name_node = nodes.get(system, name)?;
        self.module_name_length = text(system, nodes, &name_node, &mut self.module_name)?;
        self.check.note_own_module(system, nodes, name)?;
        let attrs = nodes.get(system, name)?.next;
        let mut has_ns_comp = false;
        if attrs != NO_NODE {
            let mut lang = [0u8; NAME_BYTES];
            if let Some(n) =
                crate::shape::shape::attr_text(system, nodes, attrs, b":language", &mut lang)?
            {
                let v = &lang[..n];
                self.c_or_cpp = v == b"c" || v == b"c++" || v == b":c" || v == b":c++";
                self.is_cpp = v == b"c++" || v == b":c++";
            }
            let mut comp = [0u8; NAME_BYTES];
            if crate::shape::shape::attr_text(system, nodes, attrs, b":compartment", &mut comp)?
                .is_some()
            {
                has_ns_comp = true;
            }
        }
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"ns")?;
        self.datum(system, nodes, out, name)?;
        self.emitter.open_map(system, out)?;
        self.attrs_inner(system, nodes, out, attrs, true)?;
        if !has_ns_comp && self.unit_compartment_length > 0 {
            self.emitter.atom(system, out, b":compartment")?;
            let mut quoted = Key::new();
            quoted.put(b"\"");
            quoted.put(&self.unit_compartment[..self.unit_compartment_length]);
            quoted.put(b"\"");
            self.emitter.atom(system, out, quoted.get())?;
        }
        self.emitter.atom(system, out, b":stage")?;
        self.emitter.atom(system, out, b":lowered")?;
        self.emitter.close(system, out)?;
        self.emitter.close(system, out)
    }

    fn attrs(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        attrs: u32,
    ) -> Result<(), Error> {
        self.emitter.open_map(system, out)?;
        self.attrs_inner(system, nodes, out, attrs, false)?;
        self.emitter.close(system, out)
    }

    fn asm_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        printer: &mut cap_common::lisp::printer::Printer,
        head: &[u8],
    ) -> Result<(), Error> {
        let root = nodes.get(system, 0)?;
        let first = nodes.get(system, root.first)?.next;
        let (attrs, mut at) =
            if first != NO_NODE && crate::shape::shape::is_map(&nodes.get(system, first)?) {
                (first, nodes.get(system, first)?.next)
            } else {
                (NO_NODE, first)
            };
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, head)?;
        self.attrs(system, nodes, out, attrs)?;
        while at != NO_NODE {
            out.write(system, b" ").map_err(Error::Window)?;
            printer.datum(system, nodes, at, out)?;
            at = nodes.get(system, at)?.next;
        }
        self.emitter.close(system, out)
    }

    fn attrs_inner(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        attrs: u32,
        no_stage: bool,
    ) -> Result<(), Error> {
        let mut at = if attrs == NO_NODE {
            NO_NODE
        } else {
            nodes.get(system, attrs)?.first
        };
        while at != NO_NODE {
            let k = nodes.get(system, at)?;
            if k.next == NO_NODE {
                break;
            }
            let skip = (no_stage && nodes.is(system, &k, b":stage")?)
                || nodes.is(system, &k, b":invariant")?
                || nodes.is(system, &k, b":model")?
                || nodes.is(system, &k, b":pre")?
                || nodes.is(system, &k, b":post")?
                || nodes.is(system, &k, b":provide")?;
            if !skip {
                self.datum(system, nodes, out, at)?;
                self.datum(system, nodes, out, k.next)?;
            }
            at = v_next(system, nodes, at)?;
        }
        Ok(())
    }

    pub(super) fn private_entry(
        &mut self,
        system: &mut System,
        out: &mut Output,
    ) -> Result<(), Error> {
        self.emitter.atom(system, out, b":private")?;
        self.emitter.atom(system, out, b"true")
    }

    fn datum(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
    ) -> Result<(), Error> {
        let mut key = Key::new();
        self.check.types.datum(system, nodes, index, &mut key)?;
        self.emitter.wrap(system, out, key.get())
    }

    pub(crate) fn info(&mut self, system: &mut System, ty: Ty) -> Result<Info, Error> {
        self.check.types.info(system, ty)
    }

    pub(crate) fn class(&mut self, system: &mut System, ty: Ty) -> Result<&'static [u8], Error> {
        if ty == UNIT || ty == NEVER {
            return Ok(b"none");
        }
        let info = self.info(system, ty)?;
        if info.caps && Lower::one_capability(&info, self.check.types.cap) {
            return Ok(if self.check.realisation.soft() {
                b"pair"
            } else {
                b"cap"
            });
        }
        if !info.caps && Lower::scalar(&info) {
            if info.size <= self.xlen {
                return Ok(b"int");
            }
            if info.size == 2 * self.xlen {
                return Ok(b"pair");
            }
        }
        Ok(b"memory")
    }

    pub(crate) fn one_capability(info: &Info, cap: u64) -> bool {
        info.size == cap
            && match info.shape {
                Shape::Ptr
                | Shape::Cap
                | Shape::Own
                | Shape::Lease
                | Shape::Sealed
                | Shape::Fn
                | Shape::Signed
                | Shape::Unsigned => true,
                _ => false,
            }
    }

    fn scalar(info: &Info) -> bool {
        matches_scalar(info.shape)
    }

    pub(super) fn named_constant(
        &mut self,
        system: &mut System,
        word: &[u8],
    ) -> Result<Option<(Ty, i128)>, Error> {
        if let Some(name) = self.consts.find(system, word).map_err(Error::Window)? {
            let mut b = [0u8; CONST];
            self.const_values
                .get(system, name.index() as u64, &mut b)
                .map_err(Error::Window)?;
            let mut t = [0u8; 4];
            t.copy_from_slice(&b[..4]);
            let mut v = [0u8; 16];
            v.copy_from_slice(&b[4..20]);
            return Ok(Some((u32::from_le_bytes(t), i128::from_le_bytes(v))));
        }
        if let Some((ty, Some(v))) = self.check.types.enum_case(system, word)? {
            return Ok(Some((ty, v)));
        }
        if let Some(v) = self.check.types.constant_in(system, 0, word)?
            && let Ok(Some(d)) = self.check.declarations.value(system, word)
            && !d.function
        {
            return Ok(Some((d.ty, v as i128)));
        }
        Ok(self.check.types.limit(word))
    }

    fn signed_const(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<i128>, Error> {
        let n = nodes.get(system, index)?;
        if n.kind == Kind::Integer {
            return Ok(Some(if n.negative {
                (n.value as i128).wrapping_neg()
            } else {
                n.value as i128
            }));
        }
        if n.kind == Kind::Symbol {
            let mut w = [0u8; NAME_BYTES];
            let wl = text(system, nodes, &n, &mut w)?;
            if let Some((_, v)) = self.named_constant(system, &w[..wl])? {
                return Ok(Some(v));
            }
            return Ok(None);
        }
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(None);
        }
        let head = nodes.get(system, n.first)?;
        let mut hbuf = [0u8; NAME_BYTES];
        let hl = text(system, nodes, &head, &mut hbuf)?;
        let h = &hbuf[..hl];
        if (h == b"the" || h == b"cast" || h.starts_with(b"cast.")) && n.children == 3 {
            return self.signed_const(system, nodes, n.last);
        }
        if (h == b"neg" || h.starts_with(b"neg.")) && n.children == 2 {
            return Ok(match self.signed_const(system, nodes, head.next)? {
                Some(x) => x.checked_neg(),
                None => None,
            });
        }
        if n.children == 3 {
            let a = head.next;
            let b = n.last;
            let x = match self.signed_const(system, nodes, a)? {
                Some(v) => v,
                None => return Ok(None),
            };
            let y = match self.signed_const(system, nodes, b)? {
                Some(v) => v,
                None => return Ok(None),
            };
            if h == b"add" || h.starts_with(b"add.") {
                return Ok(x.checked_add(y));
            }
            if h == b"sub" || h.starts_with(b"sub.") {
                return Ok(x.checked_sub(y));
            }
            if h == b"mul" || h.starts_with(b"mul.") {
                return Ok(x.checked_mul(y));
            }
            if h == b"div" || h.starts_with(b"div.") {
                return Ok(x.checked_div(y));
            }
            if h == b"rem" || h.starts_with(b"rem.") {
                return Ok(x.checked_rem(y));
            }
            if h == b"or" {
                return Ok(Some(x | y));
            }
            if h == b"and" {
                return Ok(Some(x & y));
            }
            if h == b"xor" {
                return Ok(Some(x ^ y));
            }
            if (h == b"shl" || h.starts_with(b"shl.")) && (0..128).contains(&y) {
                return Ok(Some(x.wrapping_shl(y as u32)));
            }
            if (h == b"shr" || h.starts_with(b"shr.") || h == b"sar" || h.starts_with(b"sar."))
                && (0..128).contains(&y)
            {
                return Ok(Some(x.wrapping_shr(y as u32)));
            }
        }
        Ok(None)
    }

    fn constant(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: Option<&mut Output>,
        report: &mut Report,
    ) -> Result<(), Error> {
        let root = nodes.get(system, 0)?;
        let name = nodes.get(system, root.first)?.next;
        let n = nodes.get(system, name)?;
        let ty = self.parse_type(system, nodes, n.next)?;
        let mut at = nodes.get(system, n.next)?.next;
        let mut v = nodes.get(system, at)?;
        if v.kind == Kind::List && v.children == 3 {
            let h = nodes.get(system, v.first)?;
            if nodes.is(system, &h, b"the")? {
                at = v.last;
                v = nodes.get(system, at)?;
            }
        }
        let folded = if v.kind == Kind::List {
            self.check.amount(system, nodes, at)?
        } else {
            None
        };
        let signed_folded = if folded.is_none() && v.kind == Kind::List {
            self.signed_const(system, nodes, at)?
        } else {
            None
        };
        let mut named = None;
        if v.kind == Kind::Symbol {
            let mut w = [0u8; NAME_BYTES];
            let wl = text(system, nodes, &v, &mut w)?;
            named = self.named_constant(system, &w[..wl])?;
        }
        if folded.is_none()
            && signed_folded.is_none()
            && named.is_none()
            && v.kind != Kind::Integer
            && v.kind != Kind::Boolean
            && v.kind != Kind::Character
            && v.kind != Kind::Decimal
        {
            let shape = if ty != UNKNOWN {
                self.info(system, ty)?.shape
            } else {
                Shape::Unit
            };
            if ty != UNKNOWN
                && (self.class(system, ty)? == b"memory"
                    || shape == Shape::Lease
                    || shape == Shape::Ptr
                    || shape == Shape::Slice)
            {
                let ty_index = n.next;
                let init = nodes.get(system, ty_index)?.next;
                self.record_const_expr(system, nodes, &n, init)?;
                let out = match out {
                    Some(o) => o,
                    None => return Ok(()),
                };
                return self.global_from(
                    system, nodes, out, report, name, NO_NODE, ty_index, init, true,
                );
            }
            return self.unsupported(
                system,
                nodes,
                report,
                at,
                b"a constant whose value is not a number",
            );
        }
        if ty == UNKNOWN {
            return Ok(());
        }
        let value = if let Some((_, x)) = named {
            x
        } else if let Some(f) = folded {
            let info = self.info(system, ty)?;
            if info.shape == Shape::Signed && f > i128::MAX as u128 {
                return self.unsupported(system, nodes, report, at, b"a constant this large");
            }
            f as i128
        } else if let Some(sf) = signed_folded {
            sf
        } else if v.kind == Kind::Decimal {
            match self.decimal(system, nodes, report, at, ty)? {
                Some(x) => x,
                None => return Ok(()),
            }
        } else {
            self.canonical(system, &v, ty)?
        };
        let mut t = [0u8; NAME_BYTES];
        let l = text(system, nodes, &n, &mut t)?;
        let directory = self.directory;
        let index = self
            .consts
            .add(system, &directory[..self.directory_length], &t[..l])
            .map_err(Error::Window)?
            .index() as u64;
        let mut b = [0u8; CONST];
        b[..4].copy_from_slice(&ty.to_le_bytes());
        b[4..20].copy_from_slice(&value.to_le_bytes());
        if index < self.const_values.length() {
            self.const_values
                .set(system, index, &b)
                .map_err(Error::Window)?;
        } else {
            self.const_values.add(system, &b).map_err(Error::Window)?;
        }
        Ok(())
    }

    pub(super) fn own_link_name(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        raw: &[u8],
        attrs: u32,
        out: &mut [u8; NAME_BYTES],
    ) -> Result<usize, Error> {
        let unmangled = crate::analyze::inputs::has_unmangled_attr(system, nodes, attrs)?;
        if !unmangled
            && let Some(ql) = crate::analyze::inputs::qualify_symbol(
                &self.module_name[..self.module_name_length],
                raw,
                out,
            )
        {
            let _ = self.check.link_set(system, raw, &out[..ql])?;
            return Ok(ql);
        }
        let n = raw.len().min(NAME_BYTES);
        out[..n].copy_from_slice(&raw[..n]);
        let _ = self.check.link_set(system, raw, &out[..n])?;
        Ok(n)
    }

    pub(super) fn link_name(
        &mut self,
        system: &mut System,
        name: &[u8],
        out: &mut [u8; NAME_BYTES],
    ) -> Result<usize, Error> {
        if let Some(id) = self.check.spelled_as(system, name)? {
            let mut i = 0;
            while i < self.renamed_count {
                let (a, o) = self.renamed[i];
                if a == id {
                    return self.check.spelling(system, o, out);
                }
                i += 1;
            }
        }
        if let Some(l) = self.check.link_find(system, name, out)? {
            return Ok(l);
        }
        if let Some(ql) = crate::analyze::inputs::qualify_symbol(
            &self.module_name[..self.module_name_length],
            name,
            out,
        ) {
            return Ok(ql);
        }
        let n = name.len().min(NAME_BYTES);
        out[..n].copy_from_slice(&name[..n]);
        Ok(n)
    }

    fn import(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
    ) -> Result<bool, Error> {
        let root = nodes.get(system, 0)?;
        let name = nodes.get(system, root.first)?.next;
        if name == NO_NODE {
            return Ok(false);
        }
        let mut it = match self.check.interface_open(system, nodes, name, report)? {
            Some(it) => it,
            None => return Ok(false),
        };
        let mut result = Ok(());
        loop {
            match self.check.interface_next(system, &mut it, report) {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
            let mut kept = crate::analyze::analyze::Kept::new();
            if let Err(e) =
                self.check
                    .top(system, &mut it.opened.filter.nodes, 0, report, &mut kept)
            {
                result = Err(e);
                break;
            }
            if it.head.get() == b"defconst"
                && let Err(e) = self.constant(system, &mut it.opened.filter.nodes, None, report)
            {
                result = Err(e);
                break;
            }
            let renamed = it.original != crate::analyze::inputs::NO_SPELLING;
            if renamed && self.renamed_count == RENAMED {
                self.unsupported(
                    system,
                    nodes,
                    report,
                    name,
                    b"more than 256 names renamed by imports",
                )?;
            } else if renamed {
                let fr = nodes_name(system, &mut it.opened.filter.nodes)?;
                let alias = self.check.spell(system, &fr.0[..fr.1])?;
                self.renamed[self.renamed_count] = (alias, it.original);
                self.renamed_count += 1;
            }
        }
        self.check.interface_close(system, nodes, it, report)?;
        match result {
            Ok(()) => Ok(true),
            Err(e) => Err(e),
        }
    }

    fn global(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        report: &mut Report,
    ) -> Result<(), Error> {
        let root = nodes.get(system, 0)?;
        let name = nodes.get(system, root.first)?.next;
        let attrs = nodes.get(system, name)?.next;
        let ty_index = nodes.get(system, attrs)?.next;
        let init = nodes.get(system, ty_index)?.next;
        if init == NO_NODE {
            if attrs != NO_NODE {
                let mut w = [0u8; NAME_BYTES];
                if let Some(n) =
                    crate::shape::shape::attr_text(system, nodes, attrs, b":weak", &mut w)?
                    && &w[..n] == b"true"
                {
                    let mut gname = [0u8; NAME_BYTES];
                    let name_node = nodes.get(system, name)?;
                    let gn = text(system, nodes, &name_node, &mut gname)?;
                    self.emitter.open(system, out)?;
                    self.emitter.atom(system, out, b"asm-global")?;
                    self.emitter.open(system, out)?;
                    self.emitter.atom(system, out, b".weak")?;
                    self.emitter.atom(system, out, linker(&gname[..gn]))?;
                    self.emitter.close(system, out)?;
                    self.emitter.close(system, out)?;
                }
            }
            return Ok(());
        }
        self.global_from(
            system, nodes, out, report, name, attrs, ty_index, init, false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn global_from(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        report: &mut Report,
        name: u32,
        attrs: u32,
        ty_index: u32,
        init: u32,
        constant: bool,
    ) -> Result<(), Error> {
        let ty = match self.check.types.parse(system, nodes, ty_index)? {
            Parsed::Type(t) => t,
            Parsed::Bad(_) => return Ok(()),
        };
        let info = self.info(system, ty)?;
        let mut gname = [0u8; NAME_BYTES];
        let name_node = nodes.get(system, name)?;
        let gn = text(system, nodes, &name_node, &mut gname)?;
        let mut link_g = [0u8; NAME_BYTES];
        let lgn = self.own_link_name(system, nodes, &gname[..gn], attrs, &mut link_g)?;
        self.part_count = 0;
        self.top_name[..lgn].copy_from_slice(&link_g[..lgn]);
        self.top_name_length = lgn;
        self.part_symbols = 0;
        self.expand_const_aggregates(system, nodes, init, 0)?;
        if !constant && self.written.never(&gname[..gn]) {
            self.record_const_expr(system, nodes, &name_node, init)?;
        }
        self.strings_to_slices(system, nodes, init, ty, 0)?;
        self.global_parts(system, nodes, out, report, init, &link_g[..lgn], false)?;
        let whole_init = init;
        let mut init = init;
        let mut v = nodes.get(system, init)?;
        if v.kind == Kind::List && v.children == 3 {
            let h = nodes.get(system, v.first)?;
            if nodes.is(system, &h, b"the")? {
                init = v.last;
                v = nodes.get(system, init)?;
            }
        }
        let mut uninit = false;
        if v.kind == Kind::List && v.first != NO_NODE {
            let h = nodes.get(system, v.first)?;
            uninit = nodes.is(system, &h, b"uninit")?;
        }
        let zero = uninit || (v.kind == Kind::Symbol && nodes.is(system, &v, b"unit")?);
        let is_str_lit = gname[..gn].len() > 4
            && gname[..gn].starts_with(b"str.")
            && {
                let mut si = 4usize;
                let mut all_d = true;
                while si < gn {
                    if !gname[si].is_ascii_digit() {
                        all_d = false;
                        break;
                    }
                    si += 1;
                }
                all_d
            };
        let cpp_const = is_str_lit
            || gname[..gn].starts_with(b"__cap_me_vals_")
            || (attrs != NO_NODE
                && !self.written.mutable_type(system, nodes, ty_index)?
                && attrs_is_cpp_const(system, nodes, attrs)?);
        let sealed = self.check.declarations.sealed(&gname[..gn]);
        let read_only = sealed.is_none()
            && !zero
            && (constant
                || (cpp_const || self.written.never(&gname[..gn]))
                    && self.holds_no_address(system, nodes, whole_init, ty)?);
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"global")?;
        self.emitter.atom(system, out, linker(&link_g[..lgn]))?;
        self.emitter.open_map(system, out)?;
        self.attrs_inner(system, nodes, out, attrs, false)?;
        if let Some(s) = sealed {
            let mut key = Key::new();
            key.put(b"__export.sealing_type.")
                .put(&s.compartment[..s.compartment_length])
                .put(b".")
                .put(&s.key[..s.key_length]);
            self.emitter.atom(system, out, b":sealed-key")?;
            self.emitter.text(system, out, key.get())?;
        }
        if read_only {
            self.emitter.atom(system, out, b":read-only")?;
            self.emitter.atom(system, out, b"true")?;
        }
        self.emitter.close(system, out)?;
        let fam_extra = self.fam_extra_bytes(system, nodes, init, ty)?;
        let (size, align) = if sealed.is_some() {
            let a = if info.align < 8 { 8 } else { info.align };
            let (total, align) = self.padded(8 + info.size + fam_extra, a);
            (total - 8, align)
        } else {
            self.padded(info.size + fam_extra, info.align)
        };
        self.emitter.number(system, out, size as i128)?;
        self.emitter.number(system, out, align as i128)?;
        let mut path = [0u8; crate::analyze::inputs::PATH];
        if let Some(pl) = self.included(system, nodes, init, &mut path)? {
            return self.global_bytes(
                system,
                nodes,
                out,
                report,
                init,
                &path[..pl],
                info.size,
                size,
            );
        }
        if v.kind == Kind::Integer || v.kind == Kind::Boolean || v.kind == Kind::Character {
            let value = self.canonical(system, &v, ty)?;
            self.emitter.number(system, out, value)?;
        } else if v.kind == Kind::Decimal {
            let value = self.decimal(system, nodes, report, init, ty)?.unwrap_or(0);
            self.emitter.number(system, out, value)?;
        } else if uninit || (v.kind == Kind::Symbol && nodes.is(system, &v, b"unit")?) {
            self.emitter.atom(system, out, b"zero")?;
        } else {
            return self.global_data_named(
                system,
                nodes,
                out,
                report,
                &gname[..gn],
                init,
                ty,
                size,
            );
        }
        self.emitter.close(system, out)
    }

    pub(crate) fn unsupported(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
        index: u32,
        what: &[u8],
    ) -> Result<(), Error> {
        let mut m = crate::shape::message::Message::new();
        m.put(b"not lowered: ").put(what);
        report.error(system, nodes, b"F004", index, m.get());
        Ok(())
    }
}

pub(crate) fn linker(name: &[u8]) -> &[u8] {
    let mut i = 1;
    while i + 1 < name.len() {
        if name[i] == b'/' {
            return &name[i + 1..];
        }
        i += 1;
    }
    name
}

fn is_cast(op: &[u8]) -> bool {
    op == b"cast" || (op.len() > 5 && &op[..5] == b"cast.")
}

const RELEASE: u8 = 0;
const EMPTY: u8 = 1;
const LOAD_FILTER: u8 = 2;
const STORE_FILTER: u8 = 3;
const STRIP_TAGS: u8 = 4;

fn matches_scalar(shape: Shape) -> bool {
    match shape {
        Shape::Bool
        | Shape::Signed
        | Shape::Unsigned
        | Shape::Char
        | Shape::Float
        | Shape::Ptr
        | Shape::Fn
        | Shape::Label
        | Shape::Enum => true,
        Shape::Cap | Shape::Own | Shape::Lease | Shape::Sealed => true,
        _ => false,
    }
}

#[allow(dead_code)]
fn unused(_: Record) {}

fn matches_value(v: Value) -> bool {
    match v {
        Value::Reg(_) | Value::Pair(..) | Value::Addr(_) => true,
        _ => false,
    }
}

fn matches_imported(kind: Option<u8>) -> bool {
    kind == Some(crate::analyze::declarations::IMPORTED)
}

fn attrs_is_cpp_const(system: &mut System, nodes: &mut Nodes, attrs: u32) -> Result<bool, Error> {
    let m = nodes.get(system, attrs)?;
    if !crate::shape::shape::is_map(&m) {
        return Ok(false);
    }
    let mut found_const = false;
    let mut at = m.first;
    while at != NO_NODE {
        let k = nodes.get(system, at)?;
        if k.next == NO_NODE {
            break;
        }
        let v = nodes.get(system, k.next)?;
        let mut t = [0u8; NAME_BYTES];
        let tl = text(system, nodes, &k, &mut t)?;
        if &t[..tl] == b":mut" {
            let vl = text(system, nodes, &v, &mut t)?;
            if &t[..vl] == b"true" {
                return Ok(false);
            }
        } else if &t[..tl] == b":cpp/constexpr" {
            let vl = text(system, nodes, &v, &mut t)?;
            if &t[..vl] != b"false" {
                found_const = true;
            }
        } else if &t[..tl] == b":cpp/const" && crate::shape::shape::is_vector(&v) {
            let mut item = v.first;
            while item != NO_NODE {
                let it = nodes.get(system, item)?;
                if it.kind == Kind::Integer && !it.negative && it.value == 0 {
                    found_const = true;
                    break;
                }
                item = it.next;
            }
        }
        at = v.next;
    }
    Ok(found_const)
}
